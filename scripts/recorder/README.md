# 受控录制验证

仅使用 Windows 上从本工作树构建的测试二进制。普通构建通过显式的开始操作采集用户选择区域。测试构建编译时移除了显示器 WGC 和音频设备输入，只允许受控进程、线程、窗口类、样式和物理尺寸同时匹配的专用 HWND。测试音源由本机时钟产生的 440 Hz 和 660 Hz 合成。脚本不采集用户桌面、扬声器、麦克风、剪贴板或现有软件内容。

## 运行

PowerShell 7.4，Rust MSVC，Windows Media Foundation，Python 3 和 NumPy，ffprobe 和 FFmpeg。所有原生命令在仓库根运行。桌面时段须独占，双显示器分别为 96、120 DPI。只加载脚本时不要指定 `-Desktop`。

```powershell
pwsh -NoProfile -File scripts/recorder/run.ps1
pwsh -NoProfile -File scripts/recorder/run.ps1 -Desktop -SkipBuild -Mode Smoke
python -B scripts/recorder/verify.py <本次时间戳>
```

各次输出在 `target/m14/<UTC 时间戳>`。使用各次对应的时间戳，原始校验结果采用排他新建，保留失败证据。不要提交任何录制文件、截屏、临时目录或个人路径。

### 独立验证像素转换和尾帧

在 Windows 上用 `cargo test --release --locked -p lexift-recorder --lib` 复核窄行、非对齐行、原始及合成画面、过期与失败图层。对照实现与正式路径逐字节比较。x86-64 在运行时核实 AVX2，低于 16 个像素的行和不足一组的行尾由标量路径完成。另在空闲时单独测量。

```powershell
cargo test --release --locked -p lexift-recorder --lib -- --exact pixels::tests::nv12_release_cost --ignored --nocapture --test-threads=1
```

每个尺寸预热 4 次，交错运行两条转换路径各 80 次。每轮比较图像全部字节，只报告中位数和 P95。记录处理器分派状态，未启用 AVX2 时两边都走标量转换。此项不包含采集、用户操作、编码或磁盘耗时。成片仍按下表实测。

| 模式 | 真实操作 | 后置验证 |
| --- | --- | --- |
| Smoke | 两个设备比例，静音和双声源，第二段含暂停恢复 | `verify.py` |
| Matrix | 双屏 × 30/60 fps × 标准/高清 × 10 轮，每组交替无声和合成系统声 | `verify.py`，再运行 `negative.py` |
| Long | 1920×1080 高清 60 fps，6 段各 100 秒，5 次暂停恢复 | `verify.py`，再运行 `packet_sync.py` |
| Readiness | 每屏各暂扣五次设备回执，覆盖开始前后取消与超时、等待中关闭，每次验证工作进程退出再恢复成片 | `resilience.py` |
| Faults | 音源、权限、积压、写入、封尾、采集和显示变化等 22 项注入，每个场景回到同一进程重试 | `resilience.py` |
| Lifecycle | 20 次取消，100 次封尾交替 DPI 与音频模式，最后采样空闲进程 | `resilience.py` 并人工判读趋势 |

每种模式均用上面 Smoke 示例的命令替换模式名，所有后置脚本都接受一个 UTC 时间戳参数。Performance Counter 缺实例时保留空值。宿主没有 GPU 实例不能证明底层驱动分配为零。矩阵固定采集 640×360，Smoke 的第二个样本和 Long 均为 1080p。计时起点为后端接受开始请求，工具条或快捷键在途时间须由宿主测试另报。

1080p 成品还要校验每次暂停后的实际恢复帧。色卡编号的计时单位为 5 ms，按 18 位计数器回绕处理。每次明确暂停 360 ms，检查器用至少 300 ms 的编号间隔定位边界。编号跨越的时间包含暂停、设备排空和重新协商，单独记录为 `preceding_gap_ms`。Smoke 与 Long 应分别检出 1 和 5 个边界。每段有效画面独立达到 54 Hz。为控制回执与末帧提交各段及全片允许相对约定时长偏离最多 12 帧，少于完整暂停长度。第二次解码复核相同的实际分界，按恢复的第一帧切分闪光事件，每个 100 秒段检查 47 至 52 个事件，单列首末误差和计入不确定度的最大绝对偏差。

### 画面确认前取消与关闭

`run.ps1 -Mode Presentation` 只使用上述受控双屏窗口。每屏三次。先扣住设备就绪回执，在明确开始后等待真实目标绑定命令，暂缓呈现确认 300 ms。期间不应进入设备等待或发出采集请求。前两次在此时取消和关闭，须在 2 s 内退出。第三次正常确认呈现，允许进入设备等待，仍按原设备期限拒绝没有收到就绪的开始请求。

每次都检查原工作进程句柄、读线程、暂存目录和通知顺序，再用真实设备回执重试。取消、关闭后换新操作，注入上次未使用的呈现确认，必须拒绝。设备超时则在同一操作用新请求重试。均等待 300 ms，期间不能出现已启动通知。当次呈现确认后再核对启动，并保存 60 fps 静音片段。用 `python -B scripts/recorder/resilience.py <会话>` 独立检查六段的编号、节奏、色块、末帧和封装。此测试与 `Readiness` 分别留存，不能互相替代。

### 第二条设备回执丢失

正常录制的 `CAN_BIND` 仅表示允许接收用户开始操作。[设备就绪](../../.agents/notes/implemented/architecture/2026-12-26-recording-device-readiness.md)和取帧许可各自独立。`Readiness` 用本次请求独占的接收器扣住工作进程实际返回的 `READY`。在 96 和 120 DPI 分别运行五种情形。准备阶段可以调画质，按下开始后须真正写出一次绑定命令并进入设备等待。超时仍从首次配置发出起算五秒，取消与关闭必须在两秒内退役。读取线程、临时文件、原进程句柄和未授权帧分别检查。超时拒绝开始后在原操作重试，其他终态换新操作。每次受控重试保留 640×360、60 fps 静音成品。复核命令使用 `python -B scripts/recorder/resilience.py <本次时间戳>`，逐帧检查编号、时间戳、末帧与色彩。

宿主单独以 `host.ps1 -DeviceProof` 运行。使用先前核对过摘要的专用 `recording-images` 镜像，另传 `-Desktop -Binary $exe -Dpi 96 -Language zh`，再换 120、英语和明暗主题。音源保持静音。核验中英文错误、立即重试与倒计时按钮、热键释放、空目录、同一控制条再开始、旧错误消失及成片保存。用 `python -B scripts/recorder/host-output.py <本次时间戳>` 独立检查保存结果，另看受控窗口生成的 `record-1-device-timeout.png`。音频故障的 `-AudioProof` 仍要求重新选择音源。两组测试只能在独立的合成配置目录执行。

## 测量口径

- 检查 H.264 High、NV12 转码后的 4:2:0、BT.709 有限范围、CFR 时间戳、AAC-LC 48 kHz 立体声、帧数、颜色和编号。动态帧每秒至少实变 27/54 次。首编码 P95 不超过 750 ms，封尾 P95 不超过 2 s。同机旧版对照另列，不能由绝对阈值代替。
- `verify.py` 用 5 ms RMS 和帧区间中点估计闪光偏差，同时报告最坏量化误差。60 fps 的单事件粗量化不确定度为 10.833 ms。此法不足以单独证明首尾漂移上限。
- `packet_sync.py` 从原成品再次解码。按实际首张白色帧 PTS 和相邻安静区后首个超阈值 PCM 样本配对。比较 0.10、0.12、0.14 三档幅度阈值，将观测差及两个时基各一刻度计入误差，要求最大偏差上限不超过 50 ms、漂移上限不超过 20 ms。这里衡量文件内部的解码事件，不测量 WGC 之前的系统时延或实体发光、发声。
- 模式启动前画面是未授权标记，只有开始前才切换到动态编号。暂停期间使用禁入标记，结束前换新末帧。后置测试完整解码，检查这些标记、动态更新、颜色和音频。工作线程终止后必须能清空临时目录。

### 录制进程长时内存诊断

仅在专用 x64 Release 验证程序上使用。构建 `cargo build --release --locked --offline -p lexift-recorder --features heap-stats --example record_probe`，计算完整 SHA256 并将生成的程序独立复制到 `target/m14/bin/probe-<大写摘要前12位>.exe`。沿用上面的受控 HWND 与合成音频源。常规探针拒绝 Soak，内存探针拒绝其它录制模式。不要把它的计时与正常矩阵合并。

```powershell
pwsh -NoProfile -File scripts/recorder/run.ps1 -Mode Soak -Desktop -SkipBuild -ProbeSha256 $sha
python -I -B scripts/recorder/soak.py $stamp --sha256 $sha
python -I -B scripts/recorder/test_soak.py
```

- 在同一进程上取一次基线，接着 20 次取消和 500 次封尾。交替使用两屏和静音、合成双源。每次收到服务退役确认后检查临时目录，再让外部观察者采样。没有录像留存。
- 第 2、15、45、75、105、135 秒观察同一空闲服务，再在关闭回调到达且释放控制器后第 2、15 秒取值。每个时间点都有原生和外部计时。末段 CPU 指观察间隔 105 到 135 秒内该进程在一个逻辑处理器上的占比，包含测量开销。
- [独立复核](soak.py)要求 529 对连续回执、来源和程序摘要一致、无残留可见窗或文件。通过 [HeapSummary](https://learn.microsoft.com/windows/win32/api/heapapi/nf-heapapi-heapsummary) 读取当前进程的默认堆，分别报告 [HEAP_SUMMARY](https://learn.microsoft.com/windows/win32/api/heapapi/ns-heapapi-heap_summary) 中的分配、提交与保留字节。该观察程序需要 Windows 10 Build 20348 及以上。每百次封尾取中位数，末 250 次另报线性斜率。表中保留 Rust 仍在使用的请求字节、默认进程堆已分配和已提交字节、虚拟内存各类提交量以及整个进程私有字节。它们的范围重叠，不能相加。缺失计数单列。诊断程序只报告观测结果，需另行判断增长和回收。
- 独立试验中用同一程序把 `-Mode Soak` 换为 `-Mode SoakTrim`。复核该组时须加 `--optimized`，保留自然静置组不变。试验在最后一次退役 65 秒后，仅请求本诊断进程的默认堆执行一次 [HeapOptimizeResources](https://learn.microsoft.com/windows/win32/api/heapapi/nf-heapapi-heapsetinformation)。传入非空堆句柄和 [当前版本结构](https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-heap_optimize_resources_information)，记录发生时刻与调用耗时。该操作允许 Windows 回收空闲内存，不能保证回收量。未调用工作集裁减，也未修改其它堆。两种模式都可以用原复核命令再加 `--audit` 只读重算。

## 实机记录

| 证据时间戳 | 结果 |
| --- | --- |
| 20261214T164200.5468567Z | 首轮源窗口分步绘制造成标记撕裂。随后主动中止 164213.4984633Z，改用完整离屏缓冲一次提交 |
| 20261214T164325.0607567Z | 进程内早期版十分钟 36,002 帧，动态 59.998 Hz |
| 20261214T165337.4576075Z | 早期版 80 片通过，首编码与封尾 P95 分别 546.465 和 323.733 ms |
| 20261214T170022.5280098Z | 早期版宿主句柄 353 增至 793，不能交付。改为每次受控采集使用独立同镜像子进程、单个共享槽和结束时退役的 Job |
| 20261214T171027.3944819Z | 隔离首测在 120 DPI 被几何守卫拒绝。修正主控 PMv2 后 171053.1213882Z 通过 |
| 20261214T171320.1377573Z | 隔离后 80 片全解码通过，最低 30/60 Hz，P95 738.945/728.252 ms。针对设备启动和封尾开销增设仅 D3D 预热，正式首尾分别授权新 WGC 数据 |
| 20261214T171753.0036746Z | 隔离十分钟 36,003 帧，59.998 Hz，28,803,072 个连续 PCM 帧，301 对事件。粗估原始漂移 10 ms、上限 31.667 ms。精细复核偏差上限 27.621 ms、首尾漂移 5.667 ms、上限 5.783 ms |
| 20261214T174503.6402958Z | 预热双屏 Smoke 通过，首编码 278.766/194.245 ms，封尾 135.775/133.976 ms |
| 20261214T175023.8306312Z | 预热版 13 项故障各自重试通过，24 个产物独立解码通过 |
| 20261214T175108.1899381Z | 预热版 20 次取消加 100 次封尾，句柄中位数 239→241，末 50 轮斜率约零。9 线程，GDI 0、USER 2、窗口 0。私有字节中位数 8.41→29.63 MB，末 50 轮斜率约每轮 44 KB，仍需更长对照。GPU 计数器没有宿主实例 |

原生硬件音频、麦克风权限与拔插、Windows 服务实际停用、HDR、驱动对象诊断和真实显示器整屏捕获均不能由以上测试替代。

## 完整宿主路径

[录制与编辑交接清单](coverage.md) 列出命令、窗口边界和复核项。从仓库根先构建独立的测试应用。以下路径用本次构建的文件替换，不能使用普通发行包。

```powershell
cargo build --release --locked -p lexift-next --bin lexift-next --features recording-images
pwsh -NoProfile -File scripts/recorder/host.ps1
pwsh -NoProfile -File scripts/recorder/host.ps1 -Desktop -Binary target/release/lexift-next.exe -Dpi 120 -Language zh -SceneProof
python -B scripts/recorder/host-output.py <本次时间戳>
```

仅 `-Desktop` 会启动程序和双屏专用色卡。脚本检查测试进程握手、前台窗口、快捷键原有占用和每次操作的 PID。截取初始选区时，色卡将自身临时放至前台。选区确认前恢复后台、非激活样式，之后 WGC 只允许指定的合成色卡。完整测试涉及倒计时取消、暂停、继续、预览、区间调整、裁剪、跨屏、系统保存对话框的撤销与重开。使用 `-Audio` 开启双音合成，`-Hotkeys` 走已验证归属的临时快捷键，`-Delay` 检查倒计时真正到期，`-Edited` 保留画面裁剪，`-Gif` 在系统对话框中选择 GIF。

场景证据和独立成品在 `target/m14/host/<UTC 时间戳>`。程序的纯合成测试配置和原始保存文件分别放在 `target/m3/profiles/<随机 ID>`、`target/m15/dialog/<随机 ID>`。文件名、测试握手与录制对象分开管理。仅 `recording-images` 在同时核验专属路径、色卡和控件类型后从本应用的 GPUI 场景读取已排除录制的控制条和倒计时窗口。这些图像用于外观验收，不作为桌面实际显示的独立证明。预览首帧另从自有窗口读取真实显示像素，与 FFmpeg 解码的输出编号和颜色比对。


## 宿主的单项与生命周期复测

- 选择 `-FrameRate 30` 或 `-FrameRate 60`，帧率与成品节奏分别按真实选项核对。倒计时用 `-Delay -DelaySeconds 3`、`5` 或 `10`。冲突用 `-Conflict Pause`、`Finish` 或 `Both`，与实际按键和倒计时到期分开运行。
- `-Drawing` 在同一宿主先添加独立录制标注，检查切换鼠标后控制条、标注层和标注工具的窗口排除标志，实际开始再取消，核对原截图尺寸和撤销状态后进入下一次录制。
- `-Cycles 100` 在完整录制前先在同一进程内进行 100 轮创建、录制、播放、暂停、逐帧调整、关闭撤销及确认丢弃。每 4 轮选择双源并在播放前关闭试听，每 5 轮在系统保存对话框撤销一次。各轮要求旧 HWND、临时原片和录制快捷键退役，检查宿主可见窗口数，记录进程与 GPU 计数器。未覆盖编码中途取消或真实设备回环。
- 生命周期测量使用常规测试构建，禁止同时使用 `-SceneProof`。每次验证完成后用相同时间戳执行两项独立检查。审阅前后中位数、末半段斜率与空闲读数，脚本不据此自动断言无泄漏。

```powershell
cargo build --release --locked -p lexift-next --bin lexift-next --features native-tests -j 2
pwsh -NoProfile -File scripts/recorder/host.ps1 -Desktop -Binary target/release/lexift-next.exe -Dpi 96 -Language en -Cycles 100 -Audio -Hotkeys
python -B scripts/recorder/host-output.py <本次时间戳>
python -B scripts/recorder/host-lifetime.py <本次时间戳>
```

[最近实测与首次失败](../../.agents/work/media-results.md)保留双屏矩阵、原生宿主和修复后的分项数据。

## 计时、颜色及复测参数

- `-Theme light`、`-Theme dark` 配合 `-Accent lavender|lake|teal|amber|rose|graphite` 指定主题。对第一个预览帧、定位的末帧和跨屏小窗，从真实客户区底部取色核对主题与强调色。控制条与倒计时另用场景图人工检查。
- `-PointerProbe -Drawing` 在第一段开始后放置第二个专用测试窗口，确认鼠标模式下窗口接收两组按下与释放、拖动和一次滚轮，退出后确保该 HWND 已销毁。WGC 的来源仍仅为开始时指定的色卡窗口。
- `-Replay` 从末帧按空格重新播放，并核对结束时的帧。通过 `-PlaybackRate 1.5x` 或 `2x` 核验导出倍速。混音 MP4 可加 `-OutputSound Half` 或 `Remove` 选择成品音量和移除音轨。检查菜单、成品时长、试听静音状态、输出音频 RMS 和频率。
- 第 2 版色卡在中心增加同号标记。完整画面与中央裁剪输出均可检查首尾编号、更新率和暂停前后时钟跳变。GIF 逐帧解析原始延迟、全局调色板、循环及结束块。若只读复核既有证据，使用 `python -B scripts/recorder/host-output.py <时间戳> --audit`。旧版色卡裁剪后无保留编号，旧样本无法补证。用 `python -B scripts/recorder/test_host.py` 检查计数器回绕、双重停顿、倒退、首尾错误和错位标记等判据。
- `-MeasureIdle` 仅配合多轮测试使用。结束最后一轮后停止色卡动画，等待宿主自身的图形会话暂停与工作集回收回执，采样 15 秒空闲 CPU、句柄、线程、窗口与 GPU，再打开新录制并保存。空闲测量与每轮关窗时仍持有共享图形设备的统计分开。

## 试听与成品声音

`host.ps1 -SoundLabels` 先在正常预览读取播放、试听、时间、裁剪、速度、成品声音和保存七个控件，再将同一窗口移至另一块屏幕、收至 640×360，重新核对布局。另传 `-Binary $exe -Desktop -Dpi 96 -Language en -Theme dark`，在另一屏用 120、中文、浅色重复。分别不传音频选项、只加 `-Audio`、加 `-Audio -OutputSound Half` 和加 `-Audio -OutputSound Remove`。有源音轨时先点击试听静音。输出仍须由独立解码核对原声、减半或无音轨。只能使用受控测试程序，音频使用合成双音，不读真实设备。

[控制器](host-sound.ps1)在截图前后检查控件归属、读屏名称、启用状态、位置和尺寸。只保留几何与布尔断言。[输出复核](host-output.py)调用[布局检查](sound_layout.py)，核对两张 PNG 的摘要、宽高和跨屏比例。还要确认一行内的间隔、相对位置、图标峰值和右侧文字区域实际着色。该项不能判断字体与具体字形是否合适，另查看 `audio-wide.png` 和 `compact.png`。离线判定用 `python -I -B scripts/recorder/test_sound_layout.py`。

## 交互与保存恢复专项

下列开关仅用于同一受控测试构建，沿用前述命令、专用目录和独立验证脚本。每次运行另存证据。建议先单独运行，再组合复验。

- `-TimelineProbe` 仅接受 1× MP4。在原始时间轴连续点击、重复同一帧、逐帧前进、按住拖动时 Esc、播放中拖动和反向交叉区间把手，最后恢复全片。逐项读回客户区编号，与独立解码的源位置比较，至少一次落在非关键帧。
- `-CropProbe` 在 640×360 窗口中绘制 16×16 裁剪，移动中央，拖动边缘并用 Esc 撤销后重试，最后恢复。除可访问尺寸外，检查移位前后画面实际明暗。
- `-Hotkeys -SwapHotkeys` 在隔离配置中交换暂停与完成键。`-Hotkeys -ExternalFocus` 激活本次测试另建的普通接收窗口。对该窗口定向按 Esc，核对外部收到按键，倒计时及录制不被取消。再测试外部焦点下暂停、恢复、完成以及预览不抢焦点。
- `-Standard` 以 Windows UI Automation 读回画质与帧率的实际开关状态。先核对每次新会话初始为高清 30 fps，再切至标准，并检验目标帧率和画质。
- `-Theme system` 只观察应用画面解析出的浅色或深色，跨屏前后要求一致。不切换操作系统的个人外观设置。
- `-Audio -SyntheticInput Mixed|System|Microphone` 只选择原生测试构建内的合成音源。先核对新录制默认无声。独立解码按音源验证频率、声道、音量及失真，不要切换至正式设备构建。
- `-FinishPaused` 在一次完整暂停和恢复后再次暂停，保持至少 1.21 秒，暂停中直接完成。另测有效时长区间和仅末帧出现的新标记，不能将暂停时长写进流。
- `-Hotkeys -InputProbe` 仅在录制专用标注层内验证连续绘制时的两键守卫、编辑合成中英文时忽略暂停、完成后进入预览。用定向 Unicode 和 UIA 读回，不是中文输入法组词测试。与外部焦点专用场景分开运行。
- `-Drawing -MoveBars` 通过各自独立的可访问拖动柄移动录制控制条与标注工具条，每次都核对另一窗口没有跟随。可叠加 `-PointerProbe` 观察收起工具后的实际输入。
- `-WindowProbe` 在录制预览上实际拖动标题栏和右侧缩放边界，核实位置、宽度及编辑状态，并留存调整后的客户区。只在本次预览 HWND 通过命中检查后发送鼠标操作。
- `-Drawing -MoveBars -CrossBar` 验证录制控制条进入系统移动循环后，分别按 Esc、发送 WM_CANCELMODE、实际跨屏拖动。仅在本次测试 HWND 持有鼠标捕获且处于移动循环时离开原坐标，跨屏后复核 DPI、可用工作区、排除标记以及另一工具条的位置。
- `-Drawing -CancelWith Escape|AltF4` 逐一打开画质、音源及倒计时菜单，按 Esc 后仅返回控制条。实际开始录制后，用指定的本地键取消，检查旧图、撤销历史、热键及临时目录，再开始录制。该用例不能叠加另一个窗口持有焦点的 `-PointerProbe`。每次主录制都会核对录制与暂停两种状态下不能更改画质、音源和倒计时。
- `-KeyboardProbe` 在有音轨时实际按 M 关闭试听，按 Ctrl+S 打开另存对话框再取消，之后继续检查成品中的真实音轨。`-CancelGif Both -CloseEncoding` 在真实调色进度出现时点取消，在编码进度出现后向本次预览发原生关闭请求，分别确认没有发布、原剪辑仍在，再重试保存。
- `-CaptureLoss` 与 `-TimelineProbe` 或 `-CropProbe` 连用。拖动尚未松手时核对测试客户区 HWND、捕获归属和按键状态，发送 WM_CANCELMODE，确认实际捕获消失后再松手。时间线要读回撤销前的帧编号，裁剪要恢复到移动后的最小矩形。消息注入与真实切换前台分别计量。
- `-HelperExitProbe` 分两次终止本次预览直接拥有的同镜像保存子进程。第一次故障发生在模态窗口处于前台时，第二次先切换到有独立任务栏条目的受控窗口。两次都需核对原拥有者、标题、程序、进程、窗口和当前前台。后者必须保持外部前台，切回动作只点击经命中检查的预览标题栏。分别在切回前后确认提示、空输出目录和七项编辑状态，检查真实错误界面，然后再保存和独立解码。`-CancelGif Colors|Encoding|Both` 以真实进度区分调色分析与编码，在对应阶段取消，再按最终所选格式另存。
- `-OverwriteProbe` 在本次新建的测试目录排他创建占位文件，核对系统重名窗口的文件名、按钮和进程归属，先拒绝再同意。`-ReplacementRace` 需同时使用此前开关，另在系统询问期间由夹具用相同长度和修改时间的另一文件切换目标，核对原片、编辑状态和新目标均保留。未确认唯一测试目标时立即退出。
- `-OverwriteProbe -InPlaceRace` 在同一个受控 33 字节文件上写入不同内容，再恢复先前的修改时间。写入前必须已在同一排他句柄上确认内容摘要和时间未变。文件标识、长度和修改时间均保留时，旧的覆盖授权也必须失效，再确认后才能写入。每次运行只选一种竞争方式。
- `-Drawing -OddSelection` 用 639×359 原始选区。实际绘制边界须为向外补齐的 640×360，取消后截图尺寸和撤销栈仍是原来状态。重新录制后独立解码核对成品。
- `-Cycles 100 -CycleInterruptions -MeasureIdle` 使用不带录制取图的 native-tests Release 版本。在第 1、50 轮分析 GIF 颜色时取消，第 2、100 轮编码时向预览发关闭请求，第 3 轮编码时点取消。逐次检查保存助手退出、临时成品、原剪辑、定位、丢弃和窗口退役。仍保留每五轮一次的另存对话框取消。可先以 `-Cycles 3 -CycleInterruptions` 覆盖三种动作，短测不代替正式 100 轮。每个资源采样和编码取消分别记录 UTC 时间及轮次。

## 全流程计时和窄边

- `python -B scripts/recorder/file-negatives.py <矩阵时间戳>` 取已经全部验证的 80 段矩阵中第 1 段静音片。先确认原片和 FFmpeg 独立重编码的同内容样本都通过完整检查，再给同一检查器提供文件缺失、真实截断、少一帧、单帧色彩丢失、编号重放及更新率不足的样本。在矩阵目录下另建带时间戳的子目录保存各文件和每项实际拒绝原因。依赖本地 FFmpeg 的 libx264 编码器，应用不依赖该工具。
- `-Edited -SaveMinimum` 把实际预览裁剪到 16×16 后发布，`-TinyRecord` 从选择区域开始就只录制 16×16。二者分开运行，均可另加 `-Gif`。仅在这两种情况下色卡另绘 12×12 灰度编号。独立检查读回完整的 18 位编号，核对每一帧更新、时序、暂停前后间隔和首尾一致性。常规 640×360 样本仍使用原色块和双行编号。
- `-FineLines` 在原尺寸 640×360 视频中放置互相垂直的单像素黑白条纹，以及上下左右各两层宽 2 像素的黑白边框。逐帧检查横纵条纹的每对亮度、四个边界的内外层次序，任一差值低于 150 即拒绝。不能与尺寸修改、GIF、奇数选区或循环试验混用。
- `-TimingMatrix` 要求 `native-tests` Release 构建，不启用 `recording-images`。只在本次隔离配置的 `record-timing` 目录写入进程、会话号、帧率、画质和 QPC 时点。正常构建没有该入口。编码器继续使用已有的样本和封尾检查点，不做额外轮询。按下计时前已经确认控件归属，实际点击仍通过原来的 HWND 和鼠标位置检查。按前后两个 QPC 时点计算范围，取包括 25 ms 移动保护在内的保守上界。
- 用 `-Cycles 4 -TimingMatrix` 只验证路径。正式每屏使用 `-Cycles 40 -TimingMatrix`，每个画质、帧率交叉组合 10 轮，合成系统声和静音交替。每轮完成后原生关闭播放器并检查资源与未提交临时文件。最后一段完整录制另存并独立解码。它与后端逐帧独立解码的 80 个矩阵成品是两组不同证据。

```powershell
pwsh -NoProfile -File scripts/recorder/host.ps1 -Desktop -Binary target/release/lexift-next.exe -Dpi 96 -Language en -Cycles 40 -TimingMatrix -Audio -SyntheticInput System
python -B scripts/recorder/host-output.py <首屏时间戳>
python -B scripts/recorder/host-lifetime.py <首屏时间戳>
pwsh -NoProfile -File scripts/recorder/host.ps1 -Desktop -Binary target/release/lexift-next.exe -Dpi 120 -Language zh -Cycles 40 -TimingMatrix -Audio -SyntheticInput System
python -B scripts/recorder/host-output.py <次屏时间戳>
python -B scripts/recorder/host-lifetime.py <次屏时间戳>
python -B scripts/recorder/host-timing.py <首屏时间戳> <次屏时间戳>
```

只有同镜像两屏、共 80 组有效时点才检查整组 P95 上限，启动至首个已编码样本 750 ms，停录至封尾可用 2 s。应用内的首个提交、首个编码确认和界面可操作时点分别记录。

## 色卡细节与同机对照

- `-FineLines` 与 `-FrameRate 30` 或 `-FrameRate 60`、可选的 `-Standard` 配合使用。没有要求真实系统指针，静态分辨率图案无法证明系统指针录入。
- 复核已经构建的同机基线时，只用本项目保存的 `record_probe.exe` 原样副本。把它保存在 `target/m14/bin/probe-<SHA256 前 12 位大写>.exe`，以 `pwsh -NoProfile -File scripts/recorder/run.ps1 -Desktop -SkipBuild -Mode Matrix -ProbeSha256 <完整 SHA256>` 运行。脚本核对完整哈希、固定目录及链接状态，不接受任意程序路径。常规构建不传该参数。两次测试必须串行、独占前台并分别执行逐帧检查。源码或硬件不同、系统负载不一致时单独报告，不据此归因。

## 保存选择、播放与恢复

- `-KeepPlaying` 在实际播放中请求关闭。选择继续编辑后应停在原片中的有效位置，再等 250 ms 检查不会自行前进或回到开头。
- `-PlaybackProbe` 选择速度后从原片开头再播放全片，记录两次读取时点之间的可访问时间标签及首尾画面。按已呈现源时间和测量时钟的回归斜率核对速度，允许相对偏差 12%。至少 10 个不同位置，末帧必须与实际渲染画面匹配。与 `-PlaybackRate 1.5x`、`-PlaybackRate 2x` 或原速及合成音源组合。该项使用完整画面。
- `-PublishOne` 真实拖动两端并反向越过起点，校验停在一帧区间。保存实际选中帧的客户区，在 MP4 和 GIF 中核对唯一帧的编号、帧时长及内容。可叠加画面裁剪或变速。单帧 AAC 仅检查有效、非静音与填充范围，频率和增益由更长音轨验证。
- `-UnicodeName` 只查找同镜像文件对话框里的文件名控件，确认它仍显示默认名称后写入 114 字符的中文及空格文件名并附 `.Mp4`。可随后选 GIF，核对文件名、格式自动切换与最终成品。不能与预置重名竞争同时使用。
- `-OverlongGif` 录制超过 60 秒的实际片段后选择 GIF 并提交。检查系统对话框内的中英提示、目标目录空、退出助手后剪辑未变，重新打开并另存完整 MP4。有效录制时长要求介于 60 和 66 秒之间。它与后端精确测量 60 秒边界的测试分别计量。
- `-AbortHost Capture` 或 `-AbortHost Choosing` 分别在拍摄中和已打开另存对话框时强制结束本次受控应用。只允许 `target/m14/bin/host-<SHA256 前 12 位大写>.exe` 专用副本，必须是常规 `native-tests`，需与当前哈希、进程和独立配置回执匹配。记录入口只结束本次命令启动的宿主，辅助进程必须自行结束。复验原窗口、热键、非空的私有录制目录和新目标目录均已清理，再以同一测试配置重开并正常另存。未向操作系统或其他程序发送关闭命令。
- 两个配对的矩阵完成独立检查后，可用 `python -B scripts/recorder/compare.py <基线时间戳> <当前时间戳>` 检查色卡来源一致性、时序、各档位中位和 P95 变化。任一组整体启动或停止 P95 相比该份参考高出 10% 则要求复核。比较开发快照不能单独证明达到旧版性能。

## 受控原片读取故障与文件名

只对 `target/m14/bin/host-<SHA256 前 12 个大写十六进制字符>.exe` 的一次性 `native-tests` 构建运行。每次命令都创建独立的随机配置和空目录，使用自动生成的色卡与声音。按本文前述方法核对宿主映像，并另外运行 `python -B scripts/recorder/host-output.py <时间戳>`。

- `-Hotkeys -PreviewReadLock Retry` 在受控窗口完成热键发出后打开当前录制的唯一私有文件。仅以读取权限打开并拒绝并发写入，等原编码器完成封尾。核对文件类型、链接数和大小后锁住首字节，要求另一个读句柄确实得到锁冲突。等待预览错误、重试及另存入口，编辑不可用。释放后点重试，进行正常首尾帧、播放、编辑和另存流程，逐帧核对成品。
- `-Hotkeys -PreviewReadLock Direct` 在同一读取故障后释放首字节并直接另存原片。禁用播放、裁剪和变速的前提下检查原片 SHA256、字节数、成品帧数、时基、色彩、暂停与恢复、逐帧编号和音轨。此场景不产生首尾帧截图，结果中的显示编号为空。它只验证预览不可用时的直存。
- `-ExportReadLock` 在等待另存前同样锁住原片首字节，实际选择保存，要求出现保存失败提示、目标不存在、编辑参数不变。解锁后重新另存，可分别检查直存、重编码或 GIF。可与预览读取故障组合，核对两次原片摘要相同。
- `-WrongExtension` 仅在本次预览直接拥有的专属前台模态助手中，核对焦点 Edit、助手镜像、进程、线程和默认名。把固定测试文件名换成 `Lexift Next.GiF`，格式保留默认 MP4。要求显示扩展名错误提示，不产生文件。按 Esc 撤回后编辑不变，重新按正常格式另存。`-UnicodeName` 同样只写入预先固定的名称，不接受任意文本。

真实的文件锁与首帧加载之间存在时序约束。若解码器已先读到首帧、锁定失败或读取未被拒绝，该次不能记入恢复验证。全程无控制真实音频输入、用户录像或其他窗口的步骤。

## 静止容错

`-ContentMotion Still` 在起录前停止本次自有色卡窗口的动态刷新。全片和预览真实首尾编号均须为 12345。另校验暂停时间、活动时间上下界、实际帧数和时间戳，不将零变化记为动态通过。`-ContentMotion Hold` 在已暂停并恢复的动画中加入一段 1.26 秒真正静止，再继续刷新。要求只出现一个连续静止区间，帧数和两侧时钟跳变符合实测按键与切换时间，前后两个动态区间必须各自达到 27 或 54 Hz。上述模式均以完整原速 MP4 单独执行，不更改默认动态场景的阈值。

## 受控预览窗口的独立帧时钟

仅限测试镜像和合成色卡。运行 [preview_clock](../../crates/recorder/examples/preview_clock.rs) 需提供受控预览、原始色卡两个进程及窗口标识、隔离目录身份、宿主摘要前缀、尺寸、帧数与帧率。没有这些条件时测试器直接退出。普通构建不提供测试读取路径。

1. 在仓库根执行下列构建，保存哈希一致的只读测试副本。先按前述方法另外构建并核验本轮 `host-*.exe`，设置 `$hostImage` 为对应的测试镜像相对路径。工作目录的 `target/m14/bin` 各级必须已经确认是本次测试的普通目录。
2. `-VisiblePasses 1` 用于先测一次。正式组合将 96、120 DPI 和 30、60 fps 交叉，四个组合各静音两次，合成声音三次，共 20 次。每次都从真实首帧播放到末帧。时长在首次暂停前增加 1.5 秒，确保有一个完整的闪光周期。
3. 每个会话结束后单独调用 `python -B scripts/recorder/host-output.py <时间戳>`，后续查看可用 `--audit` 重读，保留首测输出。

```powershell
cargo build --locked --release -j 2 --target-dir target/platform-check -p lexift-recorder --example preview_clock --features native-tests
if ($LASTEXITCODE) { throw 'build failed' }
$probe = 'target/platform-check/release/examples/preview_clock.exe'
$digest = (Get-FileHash -LiteralPath $probe).Hash
$target = "target/m14/bin/clock-$($digest.Substring(0,12)).exe"
if (!(Test-Path -LiteralPath $target)) {
    [IO.File]::Copy((Get-Item -LiteralPath $probe).FullName, [IO.Path]::GetFullPath($target), $false)
}
if ((Get-FileHash -LiteralPath $target).Hash -cne $digest) { throw 'unexpected clock image' }
pwsh -NoProfile -File scripts/recorder/host.ps1 -Desktop -Binary $hostImage -VisiblePasses 2 -Dpi 96 -FrameRate 30 -ClockSha256 $digest -Hotkeys -KeyboardProbe
```

[驱动](host-visible.ps1) 只启用未排除捕获且属于同一受控宿主的前台预览。探针按进程句柄、标题、线程、几何、自有色卡类名、配置回执和宿主映像二次核对。它只调用 `CreateForWindow`，不打开显示器采集，不改变捕获排除标志，不读声卡。两帧池、一个有界通知通道、一个只读暂存表面。画面不写盘，逐帧核对 RGB 色块与两排 18 位编号，仅发送时点、编号和闪光位。短测观察器单次不超过 2,048 条采样，超时和窗口失活均使本次失败。

[独立复核](visible.py) 从另存 MP4 完整解码得到编号、闪光和合成 AAC 脉冲，以首次变化画面的系统相对时点和源 PTS 对齐。分别保留控制输入到首次变化时长、CPU 读回减去合成时点的原始有符号差、首末帧、真实观察的不同画面数和变化率、时钟残差及首段可见闪光相对源文件中声音脉冲的差。观察变化率低于目标的 90%、残差超过 50 ms 或末帧残差超过 20 ms 会单独报告，保留测量文件。测试版禁用实际声音播放。以上结果无法证明设备回环、实际声音时钟、屏幕发光和物理同步。

将八组的运行时间戳按任意顺序传给 `python -B scripts/recorder/visible.py` 可以重新汇总独立预览数据。汇总检查 8 份不同原片、相同两个构建、两种 DPI、帧率和音频设置的全部组合。每次创建新的汇总文件，已有单轮数据不会重写。

### 连续呈现

在已通过短测的同一宿主上，重新编译观察器并按前述方式保存镜像和校验摘要。使用 `-VisiblePasses 1 -VisibleSeconds 12 -FrameRate 60 -Audio -Hotkeys -KeyboardProbe` 预检，再将连续时长改为 600。两项都需要 `-ClockSha256`、`-Binary` 和 `-Desktop`。启动前确认本轮独占前台和低负载时段足够覆盖实际录制、实际播放、另存与独立解码，十分钟场景至少预留 25 分钟。

录制第一个连续段后，暂停并恢复约一秒。以 640×360 画面原速播放全部录屏，采样完成后再验证另存。两档仅接受 60 fps、高清和合成双音，分别由隔离配置下的 `observe-12`、`observe-600` 目录授权。采样上限分别为 5,120 与 196,608。去掉重复画面后，输出行数不得超过源帧数。观察时只保留数字记录。播放稳定段不轮询 UIA，控件状态和末帧编号在播放前后核对。

继续用 `host-output.py` 独立核对。按第一段的首尾各保留 200 ms 的边界余量，要求其余所有完整闪光与声音脉冲各配对一次，10 分钟为 299 或 300 对。检查同一事件的文件内偏差、实际可见时点对文件参考脉冲的偏差和首末漂移。最大绝对偏差加不确定度不得超过 50 ms，漂移上限为 20 ms。窗口合成时点来自 WGC。这里只能回答用户看到的预览表面与文件时序之间的关系，测试构建未启用真实音频设备。

## 大面积高运动色卡

在 `run.ps1` 的 `Smoke` 和 `Long` 模式加 `-Dense`，保持原有合成双音源、QPC 编号、暂停禁入标记、末帧和闪光不变。1080p 色卡的下方 1,920×800 区域划成 20×10 个块，每块有两条反向移动的彩条，中心灰度由顶部 18 位编号和所在块独立确定。使用 `-SkipBuild -ProbeSha256 <完整十六进制摘要>` 时，探针必须是已归档在本项目 `target/m14/bin` 的同名镜像。

验证时先按原规则完整解码视频与音频，再由 FFmpeg 单独读出每帧 200 个区域的中心，按首轮解出的编号重算灰度。每帧的中心平均绝对误差不超过 10，单帧偏离至少 30 的块不能超过 10 个，相邻画面可辨的灰度变化占比至少 65%。每项统计和最差帧号保存在 `dense-analysis.json`。这项测试必须同时通过原来的动态更新率、颜色、编号及音轨检查。长片还要另跑 `packet_sync.py` 的逐事件声画复核。

## 录屏首次请求遇到媒体组件缺失

使用含 `native-tests` 的已核验专用宿主镜像，加 `-MissingMedia`。此项只在首个录屏会话有效。脚本核对受控程序路径和摘要。后端再次核对随机测试配置、无重解析的专用目录与自有色卡窗口。第一轮请求固定不存在的系统模块，将加载失败走到正常的退役、恢复选区和错误提示路径。第二次在同一选区按 G，重新加载真实系统组件，执行原有的录制、暂停恢复、预览、取消另存和最终保存。每轮仍需执行 `host-output.py` 完整解码。

分别记录启动后、选区已确认、首次失败后、重试成功和保存退役时，两个媒体模块在此专用进程内的加载状态。除此之外不收集模块名和路径。验收还包括提示语言、边界、选区和撤销状态、热键归还、没有未提交文件、没有残留录制与预览窗口。只在受控窗口允许读回时保存提示画面。实际系统文件保持原样，见[媒体加载决策](../../.agents/notes/implemented/architecture/2026-12-20-windows-media-loading.md)。

不注入故障时可单独指定 `-MediaModules Lazy`，校验启动与选区准备完成时没有媒体模块，首次启动录屏后两个模块已加载。专用历史对照镜像使用 `-MediaModules Linked`，校验从进程启动时起两者均存在。两组都要完成保存，检查退役后原片锁、快捷键和进程模块状态，再从快捷面板正常退出。两者均使用本项目的原生测试构建，不能将普通用户安装目录的可执行文件作为对照。

首录缺失场景的独立复核另起空闲进程运行[系统模块基准](module_reference.py)。仅在该进程打开第一个固定系统模块，并令第二项加载遇到 126，再检查与每次成功加载对应的 `FreeLibrary` 返回值。连续三次与延迟测量必须一致。Windows 仍可映射已经由调用者释放其引用的系统模块，故故障时的映射状态逐项与本机 `module-reference.json` 对照。第二个模块在成功重试之前不能出现。复查原成品时使用 `host-output.py <时间戳> --audit`，保留上次独立测量，不写回新报告。

短于两秒且加速后仅剩一个完整频谱窗的原声混合片，以画面时钟的唯一暂停边界切分两个音频区间。保留第一整秒的幅值和比率。对每段去掉首尾各 100 ms 的编码、变速重叠和音源重新起振边界，分别要求至少两个完整 100 ms 窗口。在每一窗口的两个声道逐项核对 440、660 Hz 各 ±2 Hz 的峰值均高于 0.009，二者比率介于 0.7 与 1.4，全轨采样长度、削顶、RMS 增益与频率仍单独复核。无声、单一源、单帧和移除音轨各有独立判据。

## 编码前与编码后逐行对照

在高运动长测发生画面错位时，保留原片、色卡程序、录制探针、未修改的检查器及首个失败日志。使用 [WGC 读取例程](../../crates/recorder/examples/wgc_probe.rs) 独立取值。它直接编译同一份 `capture.rs`，只在 `native-tests` 下工作。测试窗口须先通过录制模块的所有权、被动样式、尺寸、类名、焦点和生存期检查。只注册此次启动的合成色卡。此路径不经过跨进程画面交换、NV12 转换、H.264 编码、音频输入或媒体读写。全程不输出图像。

1. 使用 `cargo build --release --locked -j2 -p lexift-recorder --features native-tests --example wgc_probe --target-dir target/platform-check`，将例程复制到 `target/m14/bin/watch-<自身 SHA256 前 12 位大写>.exe`。另按前文准备已验证的 `probe-<录制探针 SHA256 前 12 位大写>.exe`。下文以 PowerShell 变量 `$observer` 和 `$recorder` 表示两个镜像各自完整的 SHA256。
2. 在独占的双屏受控窗口运行 `pwsh -NoProfile -File scripts/recorder/run.ps1 -Desktop -Dense -Mode Raw -SkipBuild -ObserverSha256 $observer`，随后执行 `python -B scripts/recorder/raw.py <本次时间戳>`。此为原始 GDI 画面来源。每次取值 12 秒，最多 8,192 次，临时帧缓冲单独复用。只保留 QPC 时点、编号和 200 个区域各四个中心点的 RGB 分量总和。退出 WGC 后再写数值证据。
3. 使用相同命令加 `-Flip`，改用同一例程的独立色卡进程，以两缓冲 DXGI 完成整张画面的呈现。分辨率、动态块图案、时间基、闪光周期、颜色和区域中心位置保持相同。该切换只限合成源，不修改应用的屏幕采集、编码器或原始 GDI 场景。
4. 使用 `pwsh -NoProfile -File scripts/recorder/run.ps1 -Desktop -Dense -Mode Smoke -SkipBuild -ProbeSha256 $recorder` 做原始录制，另加 `-Flip -ObserverSha256 $observer` 做对照录制。两组都要执行原来的 `verify.py`。进行长测时改用 `-Mode Long`，验收仍要求整片通过原验证器和第二次 `packet_sync.py`。
5. 若某个成品失败，另用 `raw.py <时间戳>` 读取同一成品。检查器重新解码、定位失败帧，并比较每行 20 个灰度块与当前编号及最接近的前八个编号的关系。每个失败帧和汇总保存在 `row-diagnostics.jsonl`。按旧编号拟合只用于诊断，不能抵消当前编号下的超标。

### 仅编码器的五秒复现

`cargo build --release --locked -j2 -p lexift-recorder --features native-tests --example row_probe --target-dir target/platform-check` 生成无窗口例程。将它复制到 `target/m14/bin/rows-<自身 SHA256 前 12 位大写>.exe`。运行 `python -B scripts/recorder/replay.py <完整 SHA256>`。不用启动受控桌面或音频设备。系统媒体编码必须可用。

[复现脚本](replay.py)只保留首次失败片段的 299 个合成编号增量。用它们重建第 14,340 至 14,639 帧和两次闪光。每次新建两份 1080p60 合成双音录屏文件，使用与应用相同的 [NV12 转换器](../../crates/recorder/src/pixels.rs)和 [Media Foundation 写入器](../../crates/media/src/codec.rs)。第一份只提供完整画面。第二份仅把第 163 帧的底三行换成早 5 ms 的图案。逐帧解码前者要求零误块，后者应当仅有这一帧的 47 块越限，且底三行对应上一编号。核对全部编号、关键帧位置、色彩信息、PTS、帧数、闪光和双声道音调。所有结果写入新建运行目录的 `replay.jsonl`，与实际录屏的结果分列。

### 录制菜单和临近倒计时

专用宿主须启用 `recording-images`。在标准单会话 `host.ps1` 命令中加入 `-SceneProof -OptionsProbe`，启动后执行 `python -B scripts/recorder/host-output.py <本次时间戳>`。该组与 Shell、图片历史及多次循环测试分开执行。

- 首次点击倒计时按钮后，读取五秒按钮的真实 UIA 矩形。在系统双击时间内向原位置再点一次。控制条应仍在前台，未出现倒计时，也不得占用快捷键或分配录制文件。
- 阅读三组 `record-menu` 的物理矩形和打开前后客户区。验收器按 96/120 DPI 核对顺序、间距、可点击尺寸及五秒按钮位置。首轮读取画质默认状态。选择标准画质时另复查三次，避免测试路径漏掉初始值。保留 `record-1-menu-1.png`、`record-1-menu-2.png`、`record-1-menu-3.png` 的 GPUI 读回，逐个检查中文和英文长度、按钮分组、对比度和遮挡。
- 另用 `-Delay -DelaySeconds 3`、`5`、`10` 分别确认主动选择可正常到期并保存。直存后的首末帧、帧率、暂停空隙、音轨、颜色及按键释放均用原检查器复核。

### 末次标注提交和取消

在同一测试构建用 `-SceneProof -Hotkeys -InputProbe -InkProbe Commit`，再用 `-InkProbe Cancel` 重复。两种都另加 `-FinishPaused` 测试暂停状态结束。仅使用受控窗口 640×360 选区和固定画笔及测试文字。不能叠加图片历史、Shell、菜单、导出编辑和故障注入。

1. 宿主在恢复、结束两次提交的合成器同步后读取已经绘制的透明墨迹层。保留四段画笔像素数、文字像素数和跨度、额外区域计数，禁止保存文字正文和墨迹图像。输入层、工具条的系统捕获排除保持原状态。
2. 独立的 WGC 信号来自后置合成色卡。采集器只在测试目录存在且所有权、窗口位置和会话匹配时读取封尾提交的两个 18 位标记。标记不一致或不是有效测试色卡时，不能生成有效报告。
3. `host-output.py` 用 [末帧检查器](ink_checks.py) 对照按键、授权、WGC 取帧、封尾和预览时钟。最后一次请求须紧接最终图层提交，最后一个 NV12 标记、预览显示编号和独立解码成品编号须相等。核对容器 PTS、播放区末帧时间、前次画笔保留和取消文字的零覆盖。
4. 对新图层协议，[成片检查器](ink_pixels.py)逐帧复核物理笔迹从 (120,184) 到 (380,180) 的增长、连续中心线、覆盖量和提交文字的可见范围。取消或拒绝的文字不能出现在任何帧。暂停时提交的文字只应出现在最后一帧。旧版没有逐点命中记录的历史证据只校验原始时序，不能参加新矩阵。
5. 复验 24 组时使用 `-SwitchProof` 和默认 60 帧、无声。两档 DPI、两种语言各执行 Commit、Cancel、暂停 Commit、暂停 Cancel、暂停 Cancel 加 `-RepeatDrawing`、暂停 Commit 加 `-RejectSwitch`。在 `python -B scripts/recorder/ink_matrix.py --sha256 <宿主大写摘要>` 后接 24 个独立时间戳。脚本重新解码并核对每个文件，不改原始报告。色卡来自自有窗口，未覆盖真实桌面。

### 动态马赛克与放大镜

使用带 `recording-images` 的受控构建，执行 `host.ps1 -Desktop -Binary <已核对路径> -DynamicInk -FrameRate 30 -Dpi 96 -Language zh`。更换两种语言、两档缩放和 30／60 帧，分别加与不加 `-FinishPaused`，合计 16 组。只允许自有后置窗口、测试配置和合成色卡，真实桌面与设备不参与。

[宿主脚本](host-effects.ps1)在明确丢弃预览之前固定临时录像的只读句柄，拒绝新写入、别名、重复硬链接及身份变化。[独立解码](effects.py)需要支持可定位 `fd:` 输入的 FFprobe 与 FFmpeg，读取同一文件对象。核对动态时码、实时效果、笔迹、切换、授权和末帧。输出只留结构化检查结果。完成后使用 `python -B scripts/recorder/effects_matrix.py --sha256 <宿主大写摘要>` 加 16 个时间戳复核。

### 录制和图片历史隔离

仅在本工作树的受控宿主使用 `-HistoryProof`。由 [历史检查](../capture-style/recording-history.ps1) 在首次进入录制前、MP4 实际保存并关闭预览后，分别打开图片历史并核对四次空列表。核对同一宿主及同一目录身份、窗口退役、导出文件从 0 变为 1。此项不读取剪贴板。每次另存生成的 `history.jsonl` 应恰有两行，操作顺序为 `before` 和 `after`。再用 `host-output.py` 对照生成文件实际 SHA256、历史检查回执和 `saved` 发布回执，并独立解码 MP4。普通宿主检查在启动前、就绪时和退役后核对六个默认 Alt 快捷键，另查两个录制专用按键。

### 切换绘制模式时的保护

`-SwitchProof` 只能在上述 `-InkProbe Commit` 或 `-InkProbe Cancel` 专项中使用。恢复时应已有两次窗口切换，结束时共四次。每组计数包含切换次数、控制面重新设置前没有确认排除的次数、工具条重新设置前没有确认排除的次数。计数描述切换中的瞬间状态。每次重新设置后还需要真实合成器回执及窗口标志确认。

- 额外使用 `-RepeatDrawing` 时，在第一次画笔完成后增加两次进入和两次退出。以独立 UIA 状态和三个原生窗口的捕获排除值复核，仍按正常动态更新率读取成品。
- 独立使用 `-FinishPaused -InkProbe Commit -SwitchProof -RejectSwitch`，其余参数为 `-SceneProof -Hotkeys -InputProbe`。测试程序在受控配置的 `record-ink` 目录创建空标记 `reject-ink-confirmation`。仅当首次恢复时已核对测试墨迹，当前确为暂停结束，窗口样式、合成器和系统捕获排除均检查成功，才模拟应用拒绝最终确认。实际窗口排除保持启用。应出现中断预览，仍可保存之前已接纳的片段。
- 拒绝组只允许 `ink-denied.json` 和 `ink-interrupted.txt` 作为本次拒绝和保留片段的证明，不得出现正常的末次确认或普通尾帧回执。最后编号必须在暂停前已提交，成品的最后编号、显示位置、原始 PTS 和时间区间分别核对。不得用正常结束时保留末帧的规则验收拒绝组。
- 切换与拒绝路径都需要检测开始与结束的进程身份、热键、成品摘要及窗口退役。只有 `host.ps1` 的原生检查和独立的 `host-output.py` 都成功才可计入对应组。新版本脚本复读历史记录时使用 `--audit`，保留首次成品和检查结果。
- 菜单组可另启用 `-OptionKeys`，检查八次 Tab 或 Shift+Tab 的实际焦点路径，以及 Enter 打开、空格确认、取消后再录。可见按钮及坐标测试与键盘操作分开汇报。

### 工作尚未结束时请求退出

只可使用本工作树 `target/m14/bin/host-<摘要前 12 位大写>.exe` 下已经验证的测试副本。在独占前台时用 `host.ps1 -Desktop -Binary $binary` 加下表任意一组。可附加 `-Dpi 96` 或 `-Dpi 120`、`-FrameRate 30` 或 `-FrameRate 60`、`-Language zh` 或 `-Language en`、主题、强调色和 `-Audio`。音频仅为合成双音调。未指定 `-Desktop` 时只校验组合和加载脚本。

| 参数 | 退出请求前后的实测判据 |
|---|---|
| `-QuitDuring Recording` | 录制时间继续增长，原色卡采集子进程和控制条有效，暂停和结束正常，保留原始 MP4 |
| `-QuitDuring Playing` | 正在播放且时间轴前进，拒绝退出后保持同一播放窗口，暂停并保存原始 MP4 |
| `-QuitDuring Export -Gif` | 在 GIF 编码时确认同一暂存文件持锁，拒绝退出后继续，发布文件的卷索引、文件号和创建时间与暂存对象一致 |
| `-QuitDuring Export -CancelGif Encoding -CloseEncoding` | 在编码时拒绝退出，再向同一预览请求关闭以取消编码。不得保留 GIF 或丢失编辑状态，重试保存后 MP4 应与原片摘要相同 |

[退出测试](host-quit.ps1)只向已验证的测试窗口发送输入。从快捷面板实际搜索退出命令，确认对应语言的被动提示和持续有效的源文件，对保存前后的原片、目标、托盘和前台状态分开取样。录制时另行核对工具条、快捷面板和提示的捕获排除值，以及客户区与测试选区的交叠面积。此处读取数值，不修改系统保护，不读取显示器画面。

完成保存、释放临时视频后，从快捷面板正常退出，复查退出码、热键、窗口、进程和线程、原始进程句柄计数、托盘注册结果和每个受控进程的 GPU 计数实例。没有进程级 GPU 内存实例时字节数为 null。连续两次核对退出状态，退出前后均需独占读回已发布文件。失败兜底清理不能作为正常退出的依据。

运行 `python -B scripts/recorder/host-output.py <本次时间戳>`。独立解码器结合 [退出回执检查](quit_checks.py) 验证 `quit.jsonl`、`quit-surfaces.json`、操作顺序、成品摘要和每帧内容。捕获排除不为 17 时，正在录制组即使已经正常退出且成品可解码，仍会保留数值并使校验失败。该检查与主动结束后台任务、操作系统注销、强制结束受控宿主的验证分开。

## 异形选区和真实快捷键冲突

`-Drawing -ShapedSelection` 使用同一专用验证宿主和两个独立的带孔三角形。先按 G，绘制、撤销、重做、退出录制，检查恢复的 PNG 与原始画笔。第二次通过更多菜单进入，导出完整外接框视频。使用 `-CancelWith Button`、`Escape` 或 `AltF4`，按需添加 `-Audio`。在 [几何检查](shape_checks.py)中独立算出选区覆盖、透明度与笔迹位置，再对视频每一帧核对两处色块。录制源是背后的独立受控窗口，这个测试不能判断桌面合成时其他窗口是否入画。

默认要求六个常驻快捷键和两个录制快捷键全部空闲。`-BusyBindings` 只用于专门的退出、异形和切换器场景，要求开始前 Alt+1、Alt+A 恰好都已被占用，测试配置将标注设为 Alt+F7。真实碰撞和完全空闲必须单列。只在本轮配置检查原有占用、实际登记的五个键以及录制两键，不触发或释放外部快捷键。每个输出按上节说明独立复核，已存在的检查结果可以用 `--audit` 只读重算。

## 音源中断

在 `recording-images` 验证宿主上使用 `-Desktop -Binary <已核对路径> -Audio -SceneProof -AudioProof`，分别指定 `-Language zh` 或 `en`、`-Dpi 96` 或 `120` 和 `-Theme light` 或 `dark`。只允许独立受控的混合音源场景。权限拒绝、未收到采样和封尾时设备断开按顺序注入。核对首次未选中错误来源，启动失败后开始与倒计时均需重新确认。保存前要求预览标题和无障碍名称准确说明中断。使用 `python -B scripts/recorder/host-output.py <本次时间戳>` 逐项检查回执、工具条和标题尺寸、MP4、动态标记与声道。该场景不触及实际设备。

后端走 `-Mode Faults`，再执行 `python -B scripts/recorder/resilience.py <本次时间戳>`。新版要求 38 个可核对的片段、22 次恢复和 18 个具备来源、阶段、故障类型的音频回执。零输出故障不得保留部分媒体。离线检查见 `test_resilience.py` 和 `test_host.py`。

## 性能样本和版本

`python -B scripts/recorder/compare.py <基准一> <当前一> <基准二> <当前二>` 分别读取四个已解码及已通过负例的 80 片矩阵。每组探针和色卡摘要须一致，每条记录独立。UI 点击路径用 `python -B scripts/recorder/host-timing.py <当前96甲> <当前120甲> <当前96乙> <当前120乙> --reference <基准96甲> <基准120甲> <基准96乙> <基准120乙>`。两工具都可用 `--read-only` 复核，默认另存带时间戳的报告。首编码 750 ms、封尾 2 s 及同机退化不超过 10% 同时核查总体和各 DPI、帧率、画质组合。任一组样本不到 20 个，只能观察。绝对达标不能代替有基准的相对门槛。

### 开始阶段的独立读数

`pwsh -NoProfile -File scripts/recorder/check-timing.ps1` 检查无界面的输入解析。`python -B scripts/recorder/test_timing.py` 检查计时与先后顺序。`python -B scripts/recorder/host-timing.py <会话> --opening` 只读一批完整的 4 或 40 次测试。在原有两端计数之间增加收到开始指令、写入器就绪、发出取帧许可、收到采集回执、首帧送到宿主、首次提交六个 QPC 读数。时间戳只在 `native-tests` 生成，不增加编码器轮询。写在封尾计时结束之后，需原有受控窗口与隔离计时目录，逐项匹配进程、轮次和原始两个端点。

每一项显示中位数和 P95，按帧率、音源另列。阶段之间可能重叠，写入器完成不代表目标绑定已经完成。发出许可至回执可能包含等待目标。不要相加各段 P95。原有镜像缺少分段读数时拒绝输出分解，完整计时仍用同一组起点和终点复算。分段结果不改变交错序列的时间、内容和资源验收。

### 交错复测完整应用

用[整组执行脚本](host-series.ps1)比较两份已经核对来源的 `native-tests` Release 宿主。放在 `target/m14/bin/host-<SHA256 大写前 12 位>.exe`，不启用画面取证、堆统计或私有指针专项特性。只比较同样的工具条交互、授权窗口、合成系统声及静音。旧版 rc.18 没有此测试协议，另用[静音服务对照](legacy/README.md)。

~~~powershell
pwsh -NoProfile -File scripts/recorder/host-series.ps1 -ReferenceSha256 $reference -CurrentSha256 $current
pwsh -NoProfile -File scripts/recorder/host-series.ps1 -ReferenceSha256 $reference -CurrentSha256 $current -Desktop
~~~

第一行只做身份预检。第二行在空闲、解锁且独占的双屏测试桌面运行，约需半小时。两份程序全程持有只读租约，依次执行基准、当前、当前、基准，各跑两屏，轮换起始屏。每屏 40 轮，96 DPI 英语，120 DPI 中文。每组另存一段受控成片并独立解码。每次序列在 `target/m14/series` 下使用新目录，记录输入、前台脚本、成片审核、退役和时间戳。失败后保留该组和此前的观察，在新目录重新测量，不能拼接残缺序列。成功只表示 320 个计时样本符合门槛，资源趋势仍须逐一检查。前台中断时 `pointer_check` 为 `position` 表示光标移位，为 `hit-test` 表示该位置命中的窗口已改变，两者都不会继续点击。

仅 Alt+A 由外部程序占用、其他受控按键都可用时，可在两条命令都加 `-BusyAnnotation`。两份程序均通过各自的隔离配置把标注映射为 Alt+F7。每轮开始和结束都复核外部按键仍占用、其他按键按原状态归还。该组仅运行静音及合成系统声，禁止用系统回环或麦克风代替。两版任一侧菜单、配置、帧数或按键分配不匹配，整次对照作废。

### 复核整组数据

[整组复核](series.py)只读取本工作树 `target/m14` 下的完整轮次。输入取自已核对的两份测试程序和上一步的时间戳。使用同一套 Python、FFmpeg、ffprobe 和 NumPy，串行执行。

~~~powershell
python -B scripts/recorder/test_series.py
python -B scripts/recorder/series.py $stamp --reference $reference --current $current
~~~

复核阶段不启动应用。程序核对基准、当前、当前、基准的顺序以及两屏交替、八份互不重复的会话、各自的五个文件摘要和测试配置。对每份保存的样片重新执行[媒体检查](host-output.py)，再从各 40 轮退役记录重算[资源报告](host-lifetime.py)。最后只读重算[两组计时](host-timing.py)，逐字段比较第一次通过的报告，再次检查原始文件身份。拒绝缺失分组、错误版本、重复会话、未通过的初次计时和内容改变。输出中的 `review_resources` 保持为真，仍要逐组核对早晚中位、后半斜率、静置和缺测。两个版本是 Next 测试构建，旧版服务性能另用[同机录制对照](legacy/README.md)。

### 预览不可用时的恢复

两语都用 `-Hotkeys -PreviewReadLock Direct -ExportReadLock` 和 `-Hotkeys -PreviewReadLock Retry -ExportReadLock`。重试可叠加 `-KeyboardProbe` 检查 Tab 和 Enter。先核对标题、恢复提示、可聚焦按钮及其相互位置，再在跨屏窄窗分开核对主操作和时间轴。预览不可用时另存仍显示强调色，时间轴处于禁用状态。重试成功后恢复时间轴及相应颜色。以 `recovery.jsonl` 核对实际 UIA 流程。首次写入成片审核后用 `python -B scripts/recorder/host-output.py <时间戳> --audit` 只读复核。

## R-10 准备耗时分段

单独的 `prepare-profile` 特性依赖 `native-tests`。只在上述受控双屏环境中运行。请求通过检查后启动独立工作进程。配置送出后，主进程初始化媒体运行时、校验编码器并分配视频缓冲，工作进程同时准备图形设备。两条路径都成功才能通知就绪。仅创建 D3D11 设备、WinRT 桥接和暂存纹理。色卡始终在后方静止，两侧禁止本次会话进入录制或音频配置。不会打开 WGC 采集会话、读取画面、启动媒体写入或接触音频端点。

~~~powershell
python -I -B scripts/recorder/test_preparation.py
cargo test --locked --offline --release -j 1 -p lexift-recorder --features prepare-profile --lib windows::preparation::tests
cargo clippy --locked --offline --release -j 1 -p lexift-recorder --all-features --all-targets -- -D warnings
pwsh -NoProfile -File scripts/recorder/run.ps1 -Mode Prepare
pwsh -NoProfile -File scripts/recorder/run.ps1 -Mode Prepare -Desktop -SkipBuild
python -I -B scripts/recorder/preparation.py <本次时间戳>
~~~

不带 `-Desktop` 的第一条 PowerShell 命令只在 `target/prepare-profile` 离线构建；同时传 `-Desktop` 可以在构建后直接测量。另可按原来的 `-SkipBuild -ProbeSha256` 路线指定同一工作树的固定摘要副本。两块屏各测 30、60 帧与标准、高画质的全部组合，三轮交错，共 24 条。每条覆盖全新进程和制备会话，从收到 Prepared 到主动 release、收到 Retired，核对测试目录始终无媒体文件。只保留相对时间及测试序号。

24 条采样之外，每屏各作一次等待中取消和一次普通重试。取消试验的管道读取线程校验设备就绪回执后暂扣转交，控制器与读取线程分别报告已到达等待点。两边均到达后才请求释放，首个回调必须是当前请求的退役通知，之后不允许有其他回调。进入等待不超过 3 秒，释放不超过 1.5 秒，二者相加仍短于 5 秒的正常就绪超时。重试走新的会话、工作进程和真实握手。输出的 `probe held`、`probe retried` 四项另列在 `cancellation`，不进入准备延迟分布。

仅测准备时仍用 56 字节配置与 24 字节 READY，不发送允许绑定的回执。专用工作进程只有通过私有管道、父进程、相同映像、合成窗口与几何校验后，才在同一输出管道附加一条 120 字节的时间表。时间表通过原 READY 时钟绑定。失败、取消和超时均沿原作业对象与关闭路径回收。普通构建与原有 `native-tests` 不编译这条扩展路径。

报告位于 `target/m14/<时间戳>/preparation-<复核时间>.json`，可加 `--read-only` 仅输出摘要。原始时间轴单位为 100 ns，汇总为微秒。

- `outer` 包含夹具额外身份校验和票据创建。`timeline` 从提交前的服务检查到实际 Prepared 通知，`retire` 单独测量。分别列出首条、后续和每屏结果。每个画质组合仅有三条，用于定位。
- `critical` 按同机 QPC 从控制器跟踪到工作进程入口、父进程认证、配置接收、映射、DPI、WinRT 初始化、显示器与色卡复验、D3D11、DXGI、WinRT 桥接、系统 WGC 库加载、暂存纹理，再回到控制器的原始 READY、诊断扩展与通知。各段只计一次。`parallel` 单列控制器在进程启动、加入私有作业、核对映像、复制句柄、配置写入及等候期间的重叠观察。
- 新的 `controller-v2` 序列把媒体运行时、编码验证和视频缓冲放在送出配置之后，这三项记录在 `parallel`。若缓冲分配晚于读到 READY，只有超出的部分进入 `critical.host_after_ready`。读取线程可能先于写线程返回，两个方向的差值分别检查。旧 `controller` 保留原始顺序，复核程序不混用两种格式。诊断扩展仍为相同的工作进程数据。
- 缺少媒体库的隔离故障在工作进程启动后触发。保留该次进程句柄，要求清理前仍在运行、清理后已退出，才返回原有的缺少组件错误。再按原来的宿主流程检查用户选区、提示、释放和重试。
- `p95_path_us` 是总耗时达到最近秩 P95 那一条请求的全部分段。分段各自的 P95 不能相加。如果 D3D11 占主导，可用物理显示器所属适配器做受控对照。并行准备所能节省的时间以两条重叠路径中较短的一条为上限。若启动至工作进程入口占主导，先在同一机器复测映像及静态导入。若首条和后续显著不同，应区分首次库加载与每轮设备创建。不得复用已退出会话的进程、跳过身份验证或提前读帧。

本项只作定位。原 `verify.py`、`compare.py`、宿主和 [rc.18 静音后端对照](legacy/README.md) 的历史证据与验收口径保持不变。优化后仍需使用原有成片验证和性能门槛重新比较。

### R-10 硬件适配器对照

下列专用构建各自包含 `native-tests`。刻意分开运行，每轮使用新的时间戳。未指定 `-Adapter` 时采用正式设备选择策略，优先按系统低功耗顺序选取本地硬件。若无合适设备或显式设备初始化失败，退回隐式硬件一次。三种实验共用 `target/prepare-profile` 下的构建缓存，复用二进制时须指定同一策略，脚本会核对内嵌标记。

~~~powershell
pwsh -NoProfile -File scripts/recorder/run.ps1 -Mode Prepare -Adapter baseline -Desktop
pwsh -NoProfile -File scripts/recorder/run.ps1 -Mode Prepare -Adapter low-power -Desktop
pwsh -NoProfile -File scripts/recorder/run.ps1 -Mode Prepare -Adapter output -Desktop
python -I -B scripts/recorder/preparation.py <对应时间戳>
~~~

[选择器](../../crates/recorder/src/windows/adapter.rs) 使用与 [设备成本探针](../../crates/platform/examples/graphics_cost.rs) 相同的 DXGI 接口。三组保留原始 BGRA 标记、默认特性级别和独立工作进程，均禁止软件和远程适配器。找不到符合条件的硬件或实际创建的设备不匹配即失败。原始帧观察器不接受实验选项，常规构建与录制共用设备选择。

| 参数 | 附加特性 | D3D11 创建及复核 |
|---|---|---|
| `baseline` | `adapter-profile` | 保留空适配器和 `D3D_DRIVER_TYPE_HARDWARE`，创建后才读取实际适配器 |
| `low-power` | `adapter-low-power` | 通过 `IDXGIFactory6::EnumAdapterByGpuPreference` 选择 `MINIMUM_POWER` 顺序中的首个本地硬件 |
| `output` | `adapter-output` | 枚举硬件的 `EnumOutputs`，核对其已连接桌面的 `HMONITOR` 等于受控色卡所在显示器 |

两种指定适配器的实验均采用 `D3D_DRIVER_TYPE_UNKNOWN`。设备创建后从 `IDXGIDevice::GetAdapter` 读回实际适配器，在本次工作进程内比较 LUID。不会记录设备名称、厂商或 LUID。准备探针从专用 120 字节时间表的版本头核对策略标识及三个结果字段。观察 `adapter` 中每屏的实际分布，`dxgi_ordinal` 表示当前 DXGI 枚举序号，`is_minimum_power` 表示实际设备是低功耗优先的首个硬件，`owns_output` 表示该设备驱动选定输出。前两者均无法证明显卡的集成或独立类型。单硬件机器通常三组一致。若控制组本身已命中低功耗首选或输出所属硬件，相应实验不会切换显卡。显示拓扑或枚举顺序发生变化时应重新配对，切勿跨机器或跨重启将序号当设备身份。

`d3d11_device` 包含实验组的选择成本。`dxgi_cast` 计入设备读回和以上分布复核，应与其他实验组的同一阶段比较。核对总准备耗时后，再用 `python -I -B scripts/recorder/legacy/prepare.py --build --adapter low-power` 构建实际成片对照。可换成 `baseline` 或 `output`。继续 [原有 Smoke、Matrix 与独立解码流程](legacy/README.md)。只有 Next 的依赖特性发生变化，旧侧和判定阈值保持原样。成片实验保留硬件核对，省去准备探针的额外分布查询和时间表。策略记录在构建收据和报告的 `next_adapter_experiment` 中。未指定该参数的历史收据仍按原清单核验。

## R-04 私有指针与录制笔迹

`pwsh -NoProfile -File scripts/recorder/pointer.ps1 -Check` 仅校验握手和合成帧。真实成片检查使用同一工作树编译的专用测试程序。必须在上述双屏环境中单独运行，FFmpeg 与 ffprobe 均须支持可寻址的 `fd:` 输入。

```powershell
cargo build --offline --locked -j 1 --release -p lexift-next --bin lexift-next --features pointer-proof --target-dir target/pointer-build
if ($LASTEXITCODE) { throw 'build failed' }
$stage = New-Item -ItemType Directory -Path ('target/pointer-stage-' + [guid]::NewGuid().ToString('N'))
$test = Join-Path $stage.FullName 'lexift-next.exe'
[IO.File]::Copy((Resolve-Path 'target/pointer-build/release/lexift-next.exe').Path, $test, $false)
$approved = (Get-FileHash -Algorithm SHA256 -LiteralPath 'target/pointer-build/release/lexift-next.exe').Hash
pwsh -NoProfile -File scripts/recorder/pointer.ps1 -Desktop -Binary $test -Sha256 $approved
```

测试程序只接受专用命令和通过父进程认证的内部录制工作进程。脚本要求 `target` 下的单链接测试副本，核对摘要及测试标记，逐屏新建 `target/m3/profiles/<随机编号>`。先用另一启动模式、错误授权码和另一屏的 HWND 分别验证退出码 71，目录必须保持原样。通过授权后，WGC 仅采集本次创建的非激活色卡窗口，以其左上角 640 × 360 物理像素为输入。私有 HCURSOR 仅用于内存解码，不读取或安装系统光标，不启用音频、键鼠、剪贴板或窗口激活。

成片使用真实录制笔迹合成器与编码器。独立解码按帧序检查初始底图、移动、反色、四边裁剪、隐藏还原及仅在末帧出现的新位置，核对原色、透明与半透明叠加、双行时间码、帧率、时长和无音轨。每屏结果和失败记录保存在 `target/m14/pointer/<UTC 时间戳>`，合成成片和空工作目录保留于对应测试目录。只有两屏均成功才写入 `complete.json`。这项检查不覆盖真实系统指针、显示器采集或前台交互。

## R-04 专用窗口上的 Windows 指针

此项会短暂移动真实指针。仅在解锁、独占、无人操作的双屏测试桌面单独运行。指定 `-WindowCursor`、专用程序及对应摘要，使用独立启动参数、授权文件和第 2 版收据。默认私有测试不具有此能力。错误模式、错误随机编号、另一屏的授权分别拒绝。正式程序和常规 `native-tests` 不得包含本特性。

```powershell
cargo build --offline --locked -j 1 --release -p lexift-next --bin lexift-next --features window-pointer-proof --target-dir target/pointer-build
if ($LASTEXITCODE) { throw 'build failed' }
$stage = New-Item -ItemType Directory -Path ('target/window-pointer-stage-' + [guid]::NewGuid().ToString('N'))
$test = Join-Path $stage.FullName 'lexift-next.exe'
$source = (Resolve-Path 'target/pointer-build/release/lexift-next.exe').Path
[IO.File]::Copy($source, $test, $false)
$approved = (Get-FileHash -Algorithm SHA256 -LiteralPath $source).Hash
pwsh -NoProfile -File scripts/recorder/pointer.ps1 -Desktop -WindowCursor -Binary $test -Sha256 $approved
```

首个允许绘制的帧到达后创建无激活测试窗口。起点在外面时短暂放置一个像素的独立测试窗口，用于指针移交。[设置指针形状](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setcursor)和[移动指针](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setcursorpos)仅从测试窗口的客户区发起。窗口类没有默认指针。不开输入钩子，不发送点击，不限制移动，不修改系统指针方案。检查空闲、前台、鼠标按键、位置和窗口归属。正常结束时复核位置和输入仍符合预期才还原起点。若用户接管，放弃测试，不追赶新位置。[最近一次输入时刻](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getlastinputinfo)只作附加检查，不单独用于判断输入来源。

采集仍仅限原色卡 HWND。指针来自 [GetCursorInfo](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getcursorinfo)，采样前后都要求当前句柄和物理坐标与测试窗口一致，只允许测试图形交给解码器。左边和上边的图标改用偏移 32 像素的热点，热点保持在客户区，图标仍跨出编码范围。隐藏状态使用空句柄。与私有测试使用相同的逐帧像素、裁剪、末帧和动态变化判据。此项不验证桌面显示器捕获、第三方应用的指针样式或系统辅助光标。

## 录制预览的真实超时通知

使用同一新版工作树的 Windows Release `native-tests` 宿主，单独复制为 `target/m14/bin/host-<SHA256 大写前 12 位>.exe`。运行前确认受控双屏桌面独占，分别覆盖 `zh`、`en` 和 96、120 DPI，浅深主题交替。每次取宿主打印的 UTC 目录名执行成片核对。

```powershell
python -I -B scripts/recorder/test_delay.py
pwsh -NoProfile -File scripts/recorder/host.ps1 -Desktop -Binary $exe -SlowPreview -Language zh -Dpi 96 -Theme light -FrameRate 30
python -B scripts/recorder/host-output.py <本次时间戳>
```

`-SlowPreview` 只允许现有受控色卡、静音 MP4、默认操作和可选的独立冲突分组。Alt+1 与 Alt+A 同时被外部占用时用 `-BusyBindings`。仅 Alt+A 被占用时用 `-BusyAnnotation`，仍需核对 Alt+1 正常注册与释放。后者也适用于 `-Hotkeys -PreviewReadLock Direct` 或 `Retry` 搭配 `-ExportReadLock` 的独立恢复测试。两种冲突分组不能同时使用。本轮不使用读锁。读取失败时的 `video-issue` 仍由 `-PreviewReadLock` 验证。测试宿主只在真实首帧解码成功后、提交呈现之前暂缓当前预览，保留原有 8 秒定时器和 `record-preview-feedback` 通知。等待有 20 秒上限，撤销或关闭沿原解码器条件变量唤醒，过期视为失败。


`preview_notice_revision = 2` 分开检查手动关闭和恢复时自动撤回。每次超时均核对预览窗前台、工具窗仍存活、可直接保存状态、通知正文和关闭按钮的双语 UIA 摘要。等待提示显示本身不能夺取焦点。

1. 第一窗仍在等待首帧时，如录制工具窗重叠，则在原显示器工作区内移动预览窗，保持尺寸，不能移动或隐藏上层工具窗。无足够空间时中止。经原有遮挡检查保存 `preview-delay-visible.png`，点击关闭提示后保存 `preview-delay-cleared.png`，两图都要求解码仍被暂缓。随后关闭并确认丢弃，核对取消标记、窗口和临时视频回收。
2. 第二窗首帧已被暂缓才发出第一窗的迟到释放信号，确认第二次超时独立到达。用 UIA 将焦点移到本窗的提示关闭按钮，不触发操作。放行首帧后要求提示在 1500 ms 内自动撤回，工具窗在 2700 ms 内实际销毁。两次撤回均须在各自预览出现后 4500 ms 内完成，排除普通的五秒自动关闭。
3. 在工具窗退役后，重新执行全客户区遮挡检查，保存 `preview-delay-resumed.png`。独立核对首帧编号以及恢复后保持暂停时通知区域的像素。无需点击编辑器，空格应能直接控制播放。继续检查时间线、另存和成片解码。保留两组一次性标记目录用于复算。

没有通知版本标识的旧报告仍按原先在首帧显示后手动关闭的流程复算，不计入自动撤回验收。所有生成文件和失败证据均留在 `target` 内。

## 只读场景与停止分段

在独占前台的测试桌面，使用带诊断的宿主副本运行 `./scripts/recorder/host.ps1 -Desktop -Binary $exe -ReadOnlyScene -SceneEnd PreviewRetry -Language en -Dpi 96`。按 Finish、PreviewRetry、SourceClosed × en、zh × 96、120 串行取 12 份报告。执行 `python -B scripts/recorder/scene.py --sha256 <宿主大写摘要> <12个时间戳>` 检查每一组的窗口归属、层级、交互、取消、恢复和丢弃结果。受控后窗提供画面，验证范围不包括显示器实际合成或最终视频中的桌面笔迹。脚本不应生成截图或视频文件。

含停止检查点的两次 Matrix 均经 verify.py 解码后，执行 `python -B scripts/recorder/sealing.py <时间戳1> <时间戳2>`。每个片段的检查点须有序、封尾时间与独立字段一致。按真实 P95 样本分解阶段，避免相加不同时刻的分位数。保留 compare.py 的完整分组门槛。用 `python -B scripts/recorder/test_scene.py` 和 `python -B scripts/recorder/test_sealing.py` 运行离线负例。

### 录制服务退役前后的进程读数

`host.ps1 -Cycles 100 -Hotkeys -Audio -MeasureIdle` 仍使用合成画面与受控声源。在最后一次关闭预览后等待图形会话自动退出。检测到 `headless` 后 1.6 秒采集一次计数并确认尚未收到 `pages`，再等到进程确认内存操作结束，静置 15 秒后取得原有的空闲读数。确认过早、进程退出或仍有可见窗口则失败。读取的都是测试进程自身的计数器。

先对最终片段运行 [host-output.py](host-output.py)，然后用 [host-lifetime.py](host-lifetime.py) 复核整段运行。对运行编号追加 `--audit` 会从原始记录复算并核对已保存报告。报告的 `release.delta` 为本次静置完成减去确认前读数，包含系统和后台线程在这段时间的变化。正数代表增加。旧记录缺少操作前的采样时不计算差值。[离线检查](test_idle_pages.py)覆盖工作集下降但私有字节增加、计数异常、时序错误与漏信号。

### 预览关闭确认与焦点

`host.ps1 -Desktop -Binary $exe -Cycles 1 -Hotkeys -DecisionKeys` 使用受控画面、静音和一次完整的取消流程。分别传 `-Language zh` 或 `-Language en`、`-Dpi 96` 或 `-Dpi 120`、`-Theme light` 或 `-Theme dark` 检查真实布局。脚本先用鼠标保留一次，再依次检查未切换焦点直接按 Enter、Escape、聚焦继续按钮回车、Tab 与 Shift+Tab 往返后聚焦丢弃回车。

[键盘脚本](host-confirmation.ps1)每次核对前台所有权、两个按钮的无障碍名称、可用性、焦点和几何。非破坏性操作返回同一预览，裁切点、播放位置和暂停状态必须一致。最后一次确认后，原有窗口和资源退役检查继续执行，用新会话完成另存和独立解码。记录只含操作、焦点、按键和比较结果。两种聚焦态的客户区截图留在对应测试目录，不进入 Git。

### 六段活动时间

与正式十分钟 `Long` 相同的 1080p60 高画质、双合成声源和两张色卡。新增的 `Segments` 只用于找出持续录制时长偏差，六段各 4 秒，暂停 360 ms。必须配合 `-Dense -Flip` 与两个受控程序的 SHA256。不能把短片当作长片验收。

~~~powershell
python -I -B scripts/recorder/test_segments.py
pwsh -NoProfile -File scripts/recorder/run.ps1 -Mode Segments -Desktop -SkipBuild -Dense -Flip -ProbeSha256 $probe -ObserverSha256 $observer
python -I -B scripts/recorder/segments.py $stamp $probe $observer
~~~

控制程序在已收到开始或恢复通知后才开始计时，等待不得短于指定时间。分开记录实际等待、发出暂停或结束前的额外时间、最后收到的运行进度、暂停时的有效时间以及末段最终成片时间。相邻累计有效时间相减得到单段长度。进度计时和接收在不同线程，收到通知后推算的起始偏移及命令开销只能用于定位，最后一段还包括输出取整。

[复算](segments.py)检查 6 段及总帧差、暂停位置、视频帧编号与音轨。短测沿用每段和合计各自最多 12 帧误差的标准，成片暂停分界与控制时钟最多相差 3 帧。对于新驱动产生的长片，先完成 [verify.py](verify.py) 与 [packet_sync.py](packet_sync.py) 的校验，再运行同一复算命令。控制器不修改产品时钟，不剪片，也不用音频补偿改变时间边界。

六段计时的控制程序在每段末尾预留最多 32 ms，余量用 Rust 标准库的[线程定时等待](https://doc.rust-lang.org/std/thread/fn.sleep.html)一次等完。Windows 本机工具链优先使用高精度计时器。保留通知接收、离开等待后再次核对绝对截止时间，以及底层失败、暂停和结束回执检查。末段定时等待期间排队的通知由后续接收处理，不拿延迟接收的时间估算开始偏移。普通短测、矩阵、故障、静置和真实应用不切换等待策略。独立时钟和断连测试使用 `cargo test --locked --offline --release -p lexift-recorder --example record_probe --features native-tests`。

## 在独立进程核对实际试听与窗口时标

[播放核验程序](../../crates/recorder/examples/playback_meter.rs)只处理自己生成的色卡。默认特性使用正式 Preview 解码与播放逻辑，独立非激活窗口按呈现确认逐帧绘制。读回端复用 [WGC 计时器](../../crates/recorder/examples/preview_clock/observe.rs)，只接受本进程创建的窗口。GPUI 界面另用实际预览组验收。启用 `native-tests` 时本程序直接拒绝启动。普通发行程序不包含这个入口。

1. 先运行 `cargo test --release --locked -p lexift-recorder --example playback_meter` 和 `python -I -B -m unittest discover -s scripts/recorder -p test_playback_meter.py`。均为离线合成结构检查，不打开窗口或设备。用 `cargo build --release --locked -p lexift-recorder --example playback_meter` 单独构建，核对程序来源和 SHA256。在 `target/m14/bin/` 下创建名称为 `meter-<大写摘要前十二位>.exe` 的输入副本，复核完整摘要。启动前只读锁定程序文件。已有文件须复核，不覆盖。
2. [启动脚本](playback-meter.ps1)接收 `-Sha256` 完整大写摘要、`-Dpi` 96 或 120、`-Fps` 30 或 60、`-Case` 方案。不带 `-Desktop` 只核对参数与文件。使用 64 位 PowerShell 7.4 及以上。实际运行必须独占前台，至少 90 秒无输入，任意输入或焦点变化中止。每轮使用新目录，跟踪启动、关闭与暂存清空。保留失败目录。
3. 默认 `silent` 只生成无声文件。使用 [Windows 进程回环](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/)限定自身进程树，不提供外部 PID、外部媒体、整机声音或麦克风入口。PCM 仅在处理当前包时访问，输出计数、能量、过零次数及 [QPC 采样时刻](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer)。没有有效包时拒绝将结果计为静音通过。
4. 其余模式须先取得允许播放的授权，显式附加 `-PlayPulses`。测试音每两秒一次，持续 80 ms，两声道为 440 Hz 与 660 Hz，合成峰值约 −48 dBFS，不调整系统音量。包括原声 `original`、半音量 `half`、仅试听静音 `mute`、移除音轨时的试听 `remove`。文件保留原轨作为输入对照，成品导出的增益、音轨存在与否须由独立导出组验证。
5. `clock` 与 `long` 分别测 4 秒与 600 秒，长测只用 60 帧。两者在播放器前后各插入 4 秒独立 WASAPI 参考音。根据 [IAudioClock 的位置和 QPC](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclock-getposition) 与 [对应频率](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclock-getfrequency)，取参考脉冲两侧位置读数的完整时间区间。拒绝不可靠读数、缓冲断流、参考区间不完整以及信号不配对。两次参考均保留检测分块的 1 ms 边界余量，不向产品加入延迟或修正。
6. `python -B scripts/recorder/playback_meter.py <会话号>` 独立核对输入 H.264、逐帧编号与时间、颜色、AAC 脉冲和实际进程回环。再次附加 `--audit` 重算并核对结果。单次成功表示观测和解码完整，是否达标另看数值。分列原始绝对差、整个参考区间下的最大偏差上界和首尾各十个事件的中位差漂移。物理声学和屏幕光子延迟需要独立仪器。
7. 每种 DPI 和帧率取两轮 `silent`、三轮 `clock` 和四种试听各一次，加一轮 `long`，共 37 个连续、互不重叠的会话。运行 `python -B scripts/recorder/playback_review.py <37 个会话号>`，重新解码全部成品，核对程序身份、帧率与增益。各声道半音量比率偏离 0.5 须小于 0.055。同步最大偏差上界 50 ms、漂移上界 20 ms。原始或参考校正的任一限值失败均返回非零并保留各自的数值。

# R-10 同机静音后端对照

比较 rc.18 的录制服务和当前 Lexift Next 录制服务。只测受控窗口、合成动态色卡和静止画面。旧版 Slint 应用、真实桌面采集、系统指针、录音设备、鼠标输入、录屏笔迹、预览及用户保存界面均不在本轮范围。不得用本轮结果替代宿主点击、音画同步或安装版验收。

## 复测

在新版工作树根目录，使用 Windows x64、MSVC Rust、PowerShell 7.4、Python 3.12+、NumPy 和支持可寻址 `fd:` 输入的 FFmpeg、ffprobe。只在独占且解锁的测试桌面运行 `--desktop`，两块显示器分别为 96 和 120 DPI。关闭其他测试、编译、负载采样后，先做 Smoke。生成目录都在 `target/m14/legacy/` 下。每次构建和会话使用各自的 32 位十六进制编号，不覆盖已有证据。

```powershell
python -I -B scripts/recorder/legacy/check.py
python -I -B scripts/recorder/legacy/prepare.py --build
```

将 `ready` 行打印的编号传给 `$build`。每次录制取 `legacy-run` 行最后一个编号作为 `$session`，先检查采集是否正常结束，再读取成片。

```powershell
python -I -B scripts/recorder/legacy/measure.py --desktop $build Smoke
python -I -B scripts/recorder/legacy/review.py $build $session
python -I -B scripts/recorder/legacy/measure.py --desktop $build Matrix
python -I -B scripts/recorder/legacy/review.py $build $session
```

Smoke 依次执行旧、新各 10 段。Matrix 按旧、新、新、旧执行四轮，每轮覆盖两种 DPI、30／60 帧、标准／高画质各 10 个动态片，另有两个不同 DPI 和帧率的静止片。共 320 个动态片与 8 个静止片。同一程序、同一对非激活色卡、同一 640 × 360 物理区域、同一静音策略。每次经过准备、开始确认、持续 2.2 秒、末帧标记、停止、封尾、保留成片、释放和回收。所有片段采集结束才做解码。Smoke 只作观察。

## 归档及隔离改动

- 版本来自 `v0.0.1-rc.18`，核对 [共存归档规则](../../coexist/archive.py) 的 `93921edddc2544df453bd962f0b83ef42eb09f45`。仅使用 `git ls-tree` 和 `git show` 读取原始对象。固定旧版 core 树、十个 Win32 源文件及许可证。临时工作区不加载旧版平台清单、应用、用户配置、桌面程序或工具包。两侧使用当前树的同一 Rust 编译器和 Release 配置，保留外部依赖版本与校验和。该条件与旧版交付包的原始编译器和链接选项可能不同。
- 旧脚本 `scripts/validate-screen-recording.ps1` 第 44–50 行调用忽略测试 `native_recording_matrix`。它可选用旧版输入控制夹具，旧版 `recording_capture.rs` 第 133、138 行直接调用显示器采集并启用系统光标。此处不运行这些入口。当前 [色卡](../Surface.cs) 不启用宿主模式，只通过原有私有消息改变色块。脚本核对已创建进程的两个窗口标识，原生程序再将 PID、线程、类、样式、可见性、非激活状态、客户区和整屏物理范围绑定到现有的 Next 录制权限。
- `screen_capture/capture.rs` 仅保留第 354–383 行的原生线程初始化守卫。旧版 `recording_capture.rs` 改为只允许这些窗口的 `CreateForWindow`，关闭并读回系统光标标志，采样前后复验权限。旧版仍保留自己的 D3D 设备创建、WGC 重建、帧到达、读回和末帧逻辑。新增权限复验会给旧侧带来少量开销。Next 走其 `native-tests` 后端和真实子进程协议。两个实现均未采集显示器内容。
- `screen_recording/mod.rs` 禁用预览、保存和真实设备模块。旧版 `audio::Sources` 的静音路径不变，设备构造固定拒绝。旧第 205 行改为只使用本轮私有工作目录。第 565 行在原始封尾诊断点提取已有计时器、帧数和内部阶段统计。旧版时钟、色彩转换、Media Foundation 软件编码器及码率算法保留原文。两边均于封尾确认后复制完整成片，复制不计入停止耗时。
- 每个构建的 `legacy.diff`、`source.json` 和 `build.json` 可逐项核对变更、源码指纹、程序摘要和工具链。构建先离线裁剪锁文件并核对所有保留的注册表依赖，再以 `--locked --offline --release -j 1` 编译。若源码已变，更换构建和会话。复查已采集结果会记录当次分析脚本摘要。

## 判据及边界

- 首编码沿用两侧服务内部从处理 Start 到首次观察到编码计数的上界，停止按处理 Finish 至封尾可用计算。旧侧包含重新建立采集和原始文件改名，当前侧包含独立生产进程回收。各自的 finalize 和 delivery 内部边界有差异，作为诊断指标保留。准备、启动通知和停止通知分别在公共控制器测量。准备加首编码只表示这两段之和，不代表用户点击至成片的整体计时。
- 原生收据按每片重算分组。复用 [同机比较阈值](../compare.py) 的最近秩 P95，总体与 8 组均需满足首编码 ≤ 750 ms、停止 ≤ 2 s、相对旧版本增加 ≤ 10%。任一组不足 20 个样本均标为观察。旧版自身的绝对门槛另列。按片计算准备加首编码，再单独核对总体及八组的同机 10% 相对门槛。该项在 `prepare_plus_encoded` 中，与 `gates` 的两个原有指标共同决定结论。不要将两列 P95 相加，也不能把合计当作实际入口点击时延。
- 所有成片独立检查 SHA256、唯一无声 H.264 High 视频流、时间基、每帧 PTS、尺寸、帧率、时长、色域、原色及编号。动态画面沿用 [逐帧校验](../verify.py) 的标记变化率和内部更新率下限 27／54 Hz。静止画面必须保留固定编号，直到最后一段受控终止标记。按帧计算 18 个标记块和 4 个固定色块中心的通道平均绝对误差。该指标只反映色块中心，不能代表全图细节或真实视频内容。
- `runs/<会话>/` 中的 `plan.json`、各轮 `native-*.jsonl`、`captured.json`、成片和 `decoded-*.jsonl` 保留逐段证据。采集失败写入阶段与轮次，解码失败继续核对其余片段且整轮不出通过结论。每次审阅独立生成 `review-*.json`。不提交生成目录、窗口标识、合成成片或任何个人路径。

## 单独计量进程树和 1080p 成片

默认的 `Smoke` 和 `Matrix` 仍为原来的 640 × 360。使用新的验证程序，把模式参数改为 `CostSmoke`、`CostMatrix`、`HdSmoke` 或 `HdMatrix`。前两组增加进程树计数，后两组同时把区域扩大为 1920 × 1080。两块合成来源都必须完整覆盖所需区域。每种假设先跑短测，不将每格一条的观察值当作 P95 达标依据。启动、停止、实际帧率、尾帧和色彩均沿用原判据。

- 两侧共用图形子系统的 x64 宿主，和正式 Windows 入口一致。构建及采集前直接核对 PE 头。控制台子系统搭配 CREATE_NO_WINDOW 在本机另起控制台宿主，会额外增加 Job 的总进程数。不把这种宿主的数据拼接到同组，也不放宽进程数要求。
- 创建一次仅用于本轮验证进程及其后代的匿名 Job。Windows 将嵌套 Job 的后代资源计入父级。仅把当前测量进程加入新 Job，不设置内存上限、不改优先级，不关联外部应用。合成来源和独立解码器在此之外。参见 [Microsoft 的嵌套作业说明](https://learn.microsoft.com/windows/win32/procthread/nested-jobs)。
- 每段在准备之前、启动回执之后、发出停止之前、成片释放之后记录[内核和用户 CPU 计数](https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-jobobject_basic_accounting_information)。实际录制区间的百分数以单个逻辑处理器为 100%，总 CPU 毫秒还包含准备、工作进程起止和复制。计数未覆盖显卡或系统合成器。核对总进程数及活动数时要求 Next 录制中有独立子进程，退役时只剩测试宿主，旧服务在同一进程内完成。若本机 Job 嵌套或计数不可用，该次测量无法成立。
- 某些 2.2 秒区间的时间计数没有增长。额外用 [Job 成员表](https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-jobobject_basic_process_id_list)逐次核对仅当前宿主和预期的工作进程。仅对已确认成员读取 [QueryProcessCycleTime](https://learn.microsoft.com/windows/win32/api/realtimeapiset/nf-realtimeapiset-queryprocesscycletime)，不保存进程 ID。累计周期必须增长，独立统计周期数，不折算为毫秒或利用率。缺失 CPU 时间的片段和对应的动态分组不报告录制期百分数，报告在 `unmeasured_cpu` 中标明，整次测量失败。保留独立解码，不能用周期数补算缺失的时间。
- 新版计量构建要求每段 Next 样本附带同一停止时刻起算的五个累计时间。分析分别计算授权、等待并处理新尾帧、提交、封装、等待工作进程回收及其余清理，独立核对封装时长和累计时序。每列 P95 仅用于诊断，不相加。旧版或早期无此字段的构建仍用原有总时间，不补造数据。
- 每轮使用该 Job 的[峰值内存](https://learn.microsoft.com/windows/win32/api/winnt/ns-winnt-jobobject_extended_limit_information)。不把它当成片段私有字节、图形设备显存或整机内存。1080p 下逐帧解码后按 4∶1 采样，核对远端三个角、标记及调色块。纯色区域和受控变化条不能代表真实桌面的纹理复杂度。
- 常规 Next 在本地优先按 DXGI 低功耗顺序选硬件。显式设备、WinRT 互操作或暂存分配失败时在绑定目标前退回默认硬件一次。`--adapter baseline` 仅保留原始隐式设备。指定适配器的诊断失败时不允许回退。
- `prepare.py --build --adapter warp` 为隔离的软件设备对照。它在验证程序目录内产生当前录制模块的私有源码副本，仅在私有副本内清空硬件候选、切换创建参数并核实实际为非远程软件设备。硬件回退、未启用测试保护或编译入其他适配器试验都会失败。原工作树中的录制实现和生产包保持原样。用 `warp.diff`、`source.json` 与 `build.json` 复核实际偏差。默认硬件组单独构建，禁止混用两个构建的片段。软件设备的适用范围见 [Microsoft WARP 文档](https://learn.microsoft.com/windows/win32/direct3darticles/directx-warp)。

## 两种尺寸的联合复核

[汇总工具](pair.py)面向同一个默认构建的两份完整报告。先分别用 `HdMatrix` 与 `CostMatrix` 测量，随后用上述 `review.py` 分别独立解码。下面的两个会话编号取自测量输出的最后一项，两个时间取自解码程序输出的 `review` 行。若一次解码中断，保留原文件，重新解码后明确指定完整报告的时间。

```powershell
python -I -B scripts/recorder/legacy/test_pair.py
python -I -B scripts/recorder/legacy/pair.py $build $hdSession $hdReviewTime $costSession $costReviewTime
```

命令只读并将 JSON 写到标准输出。核对构建及采集清单、分析脚本、每条原生记录、对应成片与解码明细的摘要、四批顺序及内容，重算计时和作业成本。需要完整的停止分段、进程周期和非零 CPU 采样。拒绝短测、强制适配器、只提供一个尺寸、缺测、重复时序、旧版绝对门槛失败或新版相对门槛失败。失败时以每次测量与解码的原始记录排查，不能用另一轮片段拼补。汇总没有再做视频解码，不推断当前工作树与受测二进制一致，也不覆盖真实显示器、音频设备或完整宿主。

## 单独诊断静止片计时

新版区间诊断另读[进程的用户与内核时间](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)。只在每片连续录制中的七个采样点读取，在同一轮核对成员数量、身份和所属作业。只记录宿主和工作进程各自的用户加内核时间，不持久化进程号、创建时间、路径或其他系统状态。没有工作进程的旧服务要求该分量为零。

`member_comparison` 分列两个接口同时为零、仅作业增长、仅成员增长、两者均增长及相差最大值。单位为 100 ns。两次系统调用并非原子采样，差异只用于定位。成员时间与周期都不能填补作业时间。原有静止诊断、短测和完整矩阵的判据分别保持。旧诊断从其受审源码识别计数格式，不补写新字段。

两种补充模式只录制静止窗口，用于核对短区间作业计时为零的现象。先运行 `python -I -B scripts/recorder/legacy/test_intervals.py`。仍须使用包含这些模式的全新构建。启动和解码的步骤与上文相同，模式分别为 `CostIntervals` 和 `HdIntervals`。

两侧按旧、新、新、旧四轮执行，在 96 DPI、30 帧和 120 DPI、60 帧各保留一段连续高画质画面。每片覆盖六个相继的 2.2 秒区间，按原定义在开始和结束处读取进程成员、时间、周期与资源计数，并增加五个内部采样点。逐段复核时钟、进程数、周期、色块、静止编号、末帧和完整视频时间。分别报告每个区间及全片的计时。单个区间 CPU 未增长时保留空值，`missing_intervals` 另行计数。全片缺测仍使本轮失败。该实验最多给出观察结果。动态样本、2.2 秒短片与双尺寸的常规比较继续按原协议单独执行，不能将本组片段或计数填入其它轮次。

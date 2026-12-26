# Lexift Next 后台启动和面板性能

早期实测、失败证据和后续定位项见 [M3 后台内存定位记录](diagnosis.md)。

在仓库根目录使用 64 位 Windows 和 PowerShell 7.4 或更新版本。先构建启用 `native-tests` 的 Release 可执行文件，复制到 `target/m3/lexift-next-native.exe`。该构建启用独立测试配置和后台就绪、渲染休眠与回收驻留页的进程标记。测试会实际使用前台、鼠标和键盘，需要可独占操作的双屏桌面，两屏分别为 100% 与 125% 缩放。

```powershell
pwsh -NoProfile -File scripts/resident/check.ps1
pwsh -NoProfile -File scripts/resident/run.ps1 -Binary target/m3/lexift-next-native.exe -Quick
pwsh -NoProfile -File scripts/resident/run.ps1 -Binary target/m3/lexift-next-native.exe
pwsh -NoProfile -File scripts/resident/run.ps1 -Binary target/m3/lexift-next-native.exe -Rounds 500 -NoSuspend
```

`check.ps1` 只检查语法、原生辅助代码编译、计时器、PID 校验和合成统计。小样执行一次启动、四轮重开和短时空闲观测，跳过休眠恢复。完整运行包含五次独立进程启动及首次唤出，最后一个进程再交替双屏重开 100 轮，观察自动休眠和恢复。每个进程以快捷面板搜索退出命令并按 Enter 正常退出。退出的英文别名还可模糊匹配主题和多区域截图的拼音，因此核对精确命令排名与退出结果。

`-Rounds` 可将轮数设为 100 到 5000 的偶数。加 `-NoSuspend` 只做一次启动、连续重开和短时空闲观测，适合单独复核增长趋势。该模式与小样的状态均为 `diagnostic`。每 50 次关闭的资源中位数、相对上一组的变化和末轮值见 `reopen.batches`。统计在进程退出后完成，避免额外采样中断连续操作。

以下选项用于定位增长来源，结果同样标为 `diagnostic`。可独立启用或组合使用。

- `-NoUia` 不访问 UIA 控件。根据 M3 面板尺寸、实际屏幕背景和焦点验证显示状态，用 `native_frame_ms` 单独记录。搜索后验证尺寸收缩，再点击唯一主题结果并核对屏幕和配置。未读取的可编辑状态、文本与结果行耗时保持空值。脚本启动时 PowerShell 可能已预加载 UIAutomationClient，另记装载状态和实际访问次数。
- `-NoToggle` 每轮仅唤出和 Escape 关闭，跳过主题查询、点击与写入。最终仍通过搜索退出命令结束进程。
- `-CollectObserver` 每 50 轮和末轮只对测试端 PowerShell 执行 .NET 垃圾回收与终结器等待，用于检查自动化客户端保留的对象。此过程会影响批次间隔。测试端与应用进程按 PID 独立计数，前者的私有内存、工作集、托管内存、线程、句柄和回收次数记录在 `observer.jsonl`。
- `-SnapshotUia` 单独对照自动化客户端的读取成本。当前打开过程只保留一个已验证面板的根引用。搜索框属性和命令行属性按次读取新快照，子元素不持有实时提供程序。要求焦点、可用性、可见区域、实际输入值及可写状态均有效。查询条件和结果排序不变。DWM 同步后再次用原有方式检查输入框和完整控件树，只依据后一次读回的坐标点击。不能与 `-NoUia` 一起用。
- `-TraceObserver` 只读取当前测试进程的句柄总数，限 `-Quick` 或 `-NoSuspend`。每次重开分别在发送快捷键前、取得面板前台、首次绑定窗口根元素、查找并验证搜索框后、搜索及复核后、关闭前和关闭后取数，见 `trials.jsonl` 的 `observer_handles`。七个点的相邻差值汇总在 `report.json` 的 `observer_handle_deltas`，保留负数。`bound` 对应第一次 `FromHandle` 返回后、调用 `FindFirst` 之前的读数。`-NoUia` 组仅在原生窗口检查前取对照读数，不绑定 UIA。结果不归入受测应用，取数时间也不从原时钟扣除。

## 观察器对照与恢复慢样本

在同一台独占测试机上用同一二进制逐条执行。先跑小样检查窗口、退出和焦点。正式对照使用两个独立的 PowerShell 进程，保持相同线程单元。另可将两次命令都换成 `-Mta` 重复比较。

```powershell
pwsh -NoProfile -File scripts/resident/check.ps1
node scripts/resident/observer.test.mjs
pwsh -NoProfile -Sta -File scripts/resident/run.ps1 -Quick -SnapshotUia -TraceObserver
pwsh -NoProfile -Sta -File scripts/resident/run.ps1 -NoSuspend -Rounds 400 -RetirementBreaks -TraceObserver
pwsh -NoProfile -Sta -File scripts/resident/run.ps1 -NoSuspend -Rounds 400 -RetirementBreaks -TraceObserver -SnapshotUia
node scripts/resident/analysis.mjs --retirement <各次会话标识> --self-test
```

进一步定位首次访问时，可以另做 `-NoSuspend -Rounds 400 -TraceObserver -NoToggle`，再分别加 `-NoUia`、`-SnapshotUia` 比较。只使用诊断报告，不混入标准长时间数据。

原来的启动、重开和恢复测量写入逐次 UIA 读取次数。查询计时内的读取次数由 `lookup_field_reads` 和 `lookup_tree_reads` 给出，含重试。全程次数由 `field_reads` 和 `tree_reads` 给出，含同步后独立复核及清空操作。离线验证器会核对所有窗口和退出请求的计数总和。`client.slow_inputs` 分列超过 50 ms 的原始输入耗时、读到输入值后等待正确结果的时间、结果出现到 DWM 同步的时间。已有旧记录只有实际可复算的时间，缺失的查询次数显示为空。

多次冷恢复使用原有 `--series`。可另跑相同参数并加 `-SnapshotUia`，用 `node scripts/resident/analysis.mjs --snapshot-series <会话标识> --self-test` 单独复核。两组都保持原始时钟、DWM、自动休眠、焦点及样本数要求。观察器变体只出诊断结果，不能替代发行验收。满 40 次恢复才能让两个屏幕各有 20 个恢复样本。任何操作员干预导致的中断都保留原证据，不能拼接为连续样本。

## 隔离与证据

每次启动使用新的 `target/m3/profiles/perf-<GUID>`。初始语言为英文，主题为浅色，已记录首启提示。启动前先尝试注册并释放 Ctrl+F9。只有收到测试进程双入口就绪标记、确认该键已注册，且受控窗口位于前台，才发送该组合键。输入、点击和取样都校验所属进程和窗口。关闭面板后须自动回到原受控窗口，进程退出后须能重新注册原键。

每次运行单独保留 `target/resident/<UTC>/`。其中 `session.json` 记录可执行文件 SHA256、系统版本、显示器和等待精度，`profiles.jsonl` 关联测试配置，`startup.jsonl`、`trials.jsonl`、`samples.jsonl`、`idle.jsonl`、`quit.jsonl` 记录原始结果，`report.json` 汇总统计。失败保留已有证据并写入 `failure.json`，不会产出完整报告。脚本不保存窗口正文、屏幕图像和剪贴板。

若启动时受控窗口失焦，`focus.jsonl` 只记归属类别及是否有新输入。存在新输入时停止。只有子进程无可见窗口且未发生新输入时才重新建立首次受控前台，并将该次启动列入复核。重开面板与关闭回焦的验证不主动重设前台。

## 读数口径

同一轮静置开始时记录一次最近输入时间标记。每次实际采样检查受控来源仍在前台、应用无可见窗口，并核对输入标记。变化即停止，不重新激活窗口，不恢复鼠标位置。仅在中断的 `failure.json` 中附加 `quiet`，分列前台状态（受控来源、无前台或已改变）、可见窗口数量和标记有无变化。不记录指针、按键、窗口身份、其他程序或实际输入时间。标记可受合成输入影响，不能推断是谁切换了前台。两次采样间短暂离开又返回且标记未改变的情况仍可能不可见。

| 字段 | 计时或判定 |
| --- | --- |
| `startup_ms` | 从调用启动助手到读到本进程双入口注册完成的 PID 标记，包括创建进程和文件观测开销。随后确认没有可见应用窗口。 |
| `foreground_ms`、`editable_ms` | 从发送真实热键到面板成为前台，再到 UIA 观察到搜索框可见、可用、聚焦且初值为空。 |
| `hotkey_to_value_ms` | 从热键按下到通过真实 Unicode 输入事件填入固定查询并由 UIA 回读相同值。包含中间检查和发送文本耗时。 |
| `input_to_value_ms`、`input_to_result_ms`、`input_to_flush_ms` | 从输入查询到回读匹配值、观察到唯一目标结果、完成一次 DWM 同步。另检查面板高度随结果收缩。同步时间是呈现的间接观测，不能精确定位显示器扫描时刻。 |
| `click_to_theme_ms` | 按下与释放鼠标到已验证面板内部固定背景点出现反向明暗值，包括 GetPixel 读回开销。移入和悬停在计时前完成，之后再单独核对主题持久化。 |
| `dismiss_to_source_ms` | 先用 Escape 清空文本并核对焦点，再从第二次 Escape 计到面板不可见且焦点返回受控窗口。75 ms 后重新检查并采集进程数据。 |
| `field_read_ms`、`tree_read_ms`、`sleep_one_ms` | 在稳定状态复读输入框与结果树，另测私有高精度定时器请求等待 1 ms 的实际时间。报告保留这些观测成本，不扣除估计值。 |

各组单独计算中位数和最近秩 P95。进程首次唤出和常规重开分开统计，后者按显示器拆分。资源沿用 `scripts/lifecycle` 的 PDH 与 Win32 计数器。缺少 GPU 计数器实例时字节值保留为 `null`。排除首轮后比较五个时间段的中位数，持续增长的项目列入 `review_rising` 并结合原始样本复核。

最后一次关闭约 1 秒后开始测量 15 秒热待机 CPU。等待约 60 秒的自动休眠标记并核对 PID，先在 `untrimmed.json` 记录 GPU 释放后的工作集、私有内存及 GPU 读数。继续空闲 5 秒后程序只调用一次系统驻留页回收，检查 `pages` 标记。再测量 15 秒休眠 CPU，分别报告单核占比及按逻辑处理器数归一的整机占比。恢复使用同一受控热键和完整搜索、点击、关闭路径。初始版本只测本地命令，选区和剪贴板上下文延迟需在接入双来源后另测。

## 诊断构建

使用 `heap-stats` 单独统计 Rust System 分配器的活跃字节。每 25 次关窗在独立 profile 记录指定大小的数量和大对象合计，未采集内存内容、参数或指针。该模式带额外开销，普通构建和 `native-tests` 均不启用。命令从仓库根目录执行。

```powershell
cargo build -p lexift-next --release --locked --features heap-stats --bin lexift-next
pwsh -NoProfile -File scripts/resident/run.ps1 -Binary target/release/lexift-next.exe -Rounds 500
python -I -B scripts/resident-allocations.py <本次输出的时间戳目录名>
```

分析结果写入测量目录的 `allocations.json`。解释内存时须结合 Windows 进程私有字节、工作集、GPU 分池计数器和 UIA 客户端状态。与 `-NoUia`、`-NoToggle` 等用例分开记录。用 `pwsh -NoProfile -File scripts/lifecycle/reclaim.ps1 -Pairs 20` 比较同一探针子进程有无回收驻留页的设备重建耗时。该对照不包含显示窗口和实际按键，不用于衡量面板首帧。

加 `-LongIdle` 会在完整测试中测量 30 秒热待机，并在上次关闭超过 121 秒后再采集一次 15 秒空闲和对象计数，最后实测自动恢复。保留设备释放和驻留页回收前后的独立读数。用[离线复核脚本](analysis.md)检查真实常驻与四窗口探针的数据完整性、趋势和计时口径。

## 休眠后首次恢复

`native-tests` 版本仅对本套件的隔离配置记录一次 `panel-recovery.json`，通过 `profiles.jsonl` 最后一项定位。三个字段均从面板开始打开时计算，单位微秒。`device_us` 截至恢复窗口能力，`prepared_us` 截至确定命令、显示器和初始布局，`shown_us` 截至宿主显示窗口。脚本从发出热键计时，覆盖热键派发、UIA 和真实输入回读，两类间隔分开解读。首次显示不依赖参数或历史事件触发尺寸更新，原生对照要求 15 个默认命令的客户区上限为 800 DIP。退出命令精确匹配排在两个拼音子序列之前，三行共 280 DIP。

## 保留复核报告

所有 `analysis.mjs` 模式只新建一次结果文件。再次复核时对同一组参数在末尾加 `--audit`，保留原先的 `--self-test` 选择。程序在内存中重新计算并逐字节检查已有报告，输出 SHA256。缺失、链接、重复写入和字节变化均会拒绝。原始目录和生成报告均限当前项目的 target。更新检查器后若报告格式变化，保留旧报告，使用当时的检查器复核历史结果。

会话、进程退出后的报告与每段空闲使用相同的逻辑处理器数。旧会话没有在启动时单列处理器数，复核其所有空闲区间是否一致。每段的 GPU 计数器实例和最忙引擎占用与同一结束样本核对。计数器未变化的 CPU 读数不能证明绝对零消耗。

## 多次启动和连续自动恢复

需要增加进程首次唤出样本或复查驱动重建延迟时，可在完整测量中指定 `-Launches 20 -RecoveryRounds 6`。前者取 5–100 个独立进程，后者取 1–100 次实际休眠。末个进程执行全部重开和休眠，每次都等待应用正常的 60 秒定时器和两个新标记。首个标记对应设备卸载，第二个对应一次工作集回收请求。必须是原进程发布的文件且时间比前次新。既有证据不清空。每次恢复交替使用主副屏，执行搜命令、核对控件与 DWM、切换外观、检查持久化和退回前台的完整路径。不能与 `-Quick` 或 `-NoSuspend` 同用。

```powershell
pwsh -NoProfile -File scripts/resident/run.ps1 -Launches 20 -RecoveryRounds 6
node scripts/resident/analysis.mjs --series <这次的时间戳> --self-test
```

`-LongIdle` 会让每轮都实际等待超过 121 秒，并测量长空闲 CPU 与对象。未指定时不评判两分钟工作集。每次关闭后的观测保存在 `recoveries.jsonl`，原始行与冷恢复、正常重开、退出分开，`report.json` 的 `idle` 保留第一次，`recovery_series` 汇总全部。内部设备计时文件仍只统计本进程的第一次。离线复核要求至少两次恢复，按原始数据重算各屏分位、资源变化和计时顺序。样本数不足 20 时冷恢复 P95 只作描述，不作达标判定。缺失记录、沿用旧标记、错屏、覆盖退出、改动统计及其他错误要拒绝。常规两份长空闲与四窗口探针对照仍沿用[复核步骤](analysis.md)。

### 对照两版的真实休眠与恢复

先按相同条件串行运行 `run.ps1`，每次都用新目录并保留对应测试程序。要求两台屏幕、标准 UIA 读取、真实热键和主题切换，恢复轮数为偶数。选择一种顺序，AB 或 ABBA。A、B 分别传入核验过的旧构建和待测构建 SHA256。下例的 `$a1` 等为 `target/resident` 下的原始运行编号。不要把 `-Quick`、`-NoSuspend` 或 `-SnapshotUia` 的诊断结果混入。

```powershell
node --test scripts/resident/idle-comparison.test.mjs scripts/resident/observer.test.mjs scripts/resident/evidence.test.mjs
node scripts/resident/analysis.mjs --idle-comparison $shaA $shaB $a1 $b1
node scripts/resident/analysis.mjs --idle-comparison $shaA $shaB $a1 $b1 $b2 $a2
```

[复核程序](analysis.mjs)从原始采样重算每次运行与原来相同的门槛，再由[对照脚本](idle-comparison.mjs)核对实际程序摘要、顺序、显示器工作区及缩放、操作系统、计数、CPU 分母和观察模式。输出写到 `target/m7/analysis`，已有同名报告则拒绝写入。对同一命令追加 `--audit` 会从原始输入重算并逐字节比较已有报告。每次休眠独立计算回收前到无图形会话观察期末尾的差值，负值代表下降。`after_reclose` 取唤醒后再次关闭窗口的读数。`difference_of_medians_mib` 为候选减去基准的中位数之差，不能把自然释放量都算到一个系统调用上。两分钟后的数据只来自 `-LongIdle`。分屏样本不足 20 次时不得据此判定 P95 达标。对照保留每组原始告警，不能替代最终构建的性能和资源验收。

## 可选分配诊断

用 `heap-stats` 独立构建和 `-Rounds 1000 -NoSuspend` 采集。运行 `python -I -B scripts/resident-allocations.py --self-test <时间戳>` 首次生成报告。复查加 `--audit`，原报告不会被覆盖。第 1 次为预热，之后每 25 次采样。分别统计 Rust 活跃分配、当前进程默认堆与 VirtualQuery 的已提交区域。这些数值彼此有重叠，不能相加，也无法反推出某一个服务的分配。任一原生计数缺失会省略整组差值。长序列后半段的首尾分别取最多 4 个样本算中位数，再计算差值。诊断构建用于定位趋势，常规发布时延另测。

首次打开和休眠恢复均逐屏计算输入框可用、结果可读和 DWM 同步的 P95。单屏低于 20 条只列描述值，判定为 `null`。两屏完整检验请指定 `-Launches 40 -Rounds 500 -RecoveryRounds 40 -LongIdle`。不能用综合值替代单屏验收。

## 长序列与画面复核

`-Rounds` 使用 100 到 5,000 的偶数，便于两屏交替覆盖。若前 1,000 次出现上升，延长同一进程的样本并复核后段。保留全程及每批结果。延长观察不能替代休眠、恢复及真实跨屏检查。

使用 `viewport.ps1 -Binary <受控宿主> -Sha256 <摘要> -Language en -Theme light` 单独启动真实冷面板。语言取 en、zh，主题取 light、dark，四种组合分别执行。每次验证软件适配器、120 和 96 DPI 的六种状态、真实搜索框边界、窗口定位和正常退出。只截有自有背景且未被遮挡的受控窗口。

使用 Python 3.12 和 Pillow 11.3.0 运行 `compare-viewport.py --before <基准宿主摘要> <四个基准目录> --after <复测宿主摘要> <四个复测目录>`。两组目录都必须是当前工作树 target 下各自的 target/preferences/时间戳。按语言与主题配对，验证元数据与每个 RGB 像素。任一像素不同都保留计数和包围框，待检查后单独重跑。没有光标、空状态或边缘豁免。

`-NoSuspend -Rounds 1600 -RetirementBreaks` 是单独的内存诊断。保留正常关闭后 75 ms 的读数，每 200 轮另在 2 和 12 秒读取同一进程快照，写入 `quiet.jsonl`。保持受控来源焦点并核对指针与输入代次。任一额外读数错过三秒以上或输入变化均停测，不能将这些停顿混入热重开与设备休眠验收。

用 `node scripts/resident/analysis.mjs --retirement <会话标识> --self-test` 独立重算完整 UIA 诊断。核对宿主摘要、开窗顺序、回焦、关闭读数、静置时钟和重复写入的样本、末次空闲及退出。报告保留每一批的读数、各时点中位数与每批相对于关闭后读数的差值，单位为字节或对象数。另列观察进程的句柄及内存，切勿累加进受测进程。`diagnostic` 禁止混入 `--series` 或常规双组验证。

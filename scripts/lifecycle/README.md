# M1 窗口退役与性能测量

在可交互的 Windows x64 双屏桌面上，用 PowerShell 7.4 或更新版本从仓库根目录执行。测试会在两块屏幕上反复打开窗口并经 SendInput 键入一个数字，请留出独占桌面时段。它不改键盘布局、输入法和剪贴板。每次发送前检查目标进程、前台、唯一可见窗口和修饰键，失焦或按键冲突时停止。

后台启动的跑测进程可能无法直接调用 AllowSetForegroundWindow 授权探针成为前台。此时首轮会在鼠标下创建专用的 Lexift Next 测试窗口，核对坐标未变且命中自己的窗口后点击一次，向探针授予前台权限并销毁该窗口。这一步在面板计时之前完成，产品本身不注入焦点按键。

```powershell
pwsh -NoProfile -File scripts/lifecycle/check.ps1
cargo build --release --locked -p lexift-next
pwsh -NoProfile -File scripts/lifecycle/run.ps1 -Rounds 2 -IdleSeconds 2 -LaunchTrials 1
pwsh -NoProfile -File scripts/lifecycle/run.ps1
pwsh -NoProfile -File scripts/lifecycle/run.ps1 -Rounds 300 -CheckSuspension
pwsh -NoProfile -File scripts/lifecycle/batches.ps1
pwsh -NoProfile -File scripts/lifecycle/device.ps1
```

`check.ps1` 只检查统计、协议和计数器，不启动应用。两轮短测仅供诊断。默认运行启动 5 次新进程，最后一次保持运行，主副屏交替进行 100 轮。每轮先检查面板能接收输入，再同时打开提示、设置和透明画布，最后反序关闭。每种角色各经历 100 次创建和销毁。脚本要求探针移除所有视图、回调和输入对象，累计创建与析构数相等，窗口枚举中不再有该进程的可见窗口。退役后留 60 ms 供框架完成异步销毁，再测一次。最后 15 秒只从外部读取计数器，不向应用发消息。

`-CheckSuspension` 在常规轮次和空闲测量结束后，要求 GPUI 切换到无窗口模式，等待显示同步线程退出后再次采样。接着打开面板，测量从重建图形设备至接受真实输入的完整时间，关闭并再次挂起。最后单独测量显式恢复及重新挂起。额外面板计入 `suspension.created` 和 `suspension.released`，常规轮次汇总不受影响。

`batches.ps1` 单独测量设备释放后的进程占用。先在副屏上热身一轮并挂起，然后运行 6 组，每组从无窗口模式自动恢复并完成 50 轮。各组均以主屏开始、副屏结束，便于比较同一缩放下的资源。热身和各组末尾均等待约 2 秒后记录挂起状态，最后另测挂起期间 15 秒空闲值。总计 301 轮，含热身共创建 1204 个视图。原先的整段测量保留，另见 `batches.recovery` 的 6 次设备重建和输入耗时。

`device.ps1` 提供不创建应用窗口、不发送输入的对照。默认反复恢复和挂起共享图形设备 60 次，每次恢复后、挂起 200 ms 后及最后一次挂起再等 6 秒后分别采样。可用 `-Probe` 指定仓库内已核对 SHA256 的探针副本。

每次运行独立写入 `target/lifecycle/<UTC 时间戳>/`。保留失败目录，修复后重新运行。

| 文件 | 解释 |
| --- | --- |
| `session.json` | 可执行文件 SHA256、Windows 内部版本和运行参数 |
| `launch.jsonl` | 进程创建前至读到就绪消息的耗时。系统文件缓存保留，首轮另列 |
| `panel.jsonl` | 面板请求至焦点和首个字符生效、原生按键至输入版本变化和视图渲染的耗时，单位 ms |
| `recovery.jsonl` | 从已释放设备的状态唤起面板，字段与 `panel.jsonl` 相同，仅在检查挂起或分组运行时生成 |
| `batches.jsonl` | 分组运行时逐组保留末轮四窗关闭和释放设备约 2 秒后的进程资源快照，组 0 表示热身 |
| `samples.jsonl` | 后台、每轮四窗共存、退役、空闲采样。进程工作集和专用字节、内核句柄、GDI/USER、线程、原生顶层窗口、视图计数及 GPU 数据 |
| `result.json` | 总体和各屏分布、资源趋势、空闲 CPU 及需复核项 |
| `failure.json` | 首次失败的轮次、操作、错误种类，输出仅含受控字段 |

## 判读

- 中位数取中间值或中间两项均值，P95 取升序中第 `ceil(0.95 × n)` 项。时延含进程间消息、状态查询及采样开销。输入目标为当前探针获得焦点的面板。渲染版本表示视图消费了输入，不能据此判断显示器已呈现像素。探针命令未走全局快捷键路径。
- CPU 同时给出单核等效占比和整机逻辑处理器归一化占比。所有内存原始值以字节计。GPU 数据使用同一 PDH 查询，按目标 PID 汇总适配器的提交、专用及共享用量，引擎利用率取该 PID 最忙的一项。缺少有效实例时记空值。引擎计数器测量采样区间，进程级 GPU 内存可能包含长期设备资源。
- `graphics` 按显示器分别统计同轮四窗共存减去关闭后的 GPU 提交差额。正值表示同一进程的提交量下降。和 `suspension` 对照，可区分常驻图形设备和临时窗口的用量。PDH 不提供逐纹理对象引用数。
- `batches.suspended` 给出从热身至末组的全部挂起值、逐次差值及相对热身和首组的变化。至少三组且每组均较上次增加、缺少有效计数器数据或挂起后 GPU 专用及共享用量任一非零，均提示复核。有限样本只反映本次负载，不能证明其他工作负载不会泄漏。
- 每种资源记录全部退役值的分布。首轮可能初始化缓存，趋势另从第二轮起分成连续五组，若第 1、3、5 组中位数严格递增且第 4 组大于第 2 组，则列为持续增长供排查。也应复核原始曲线和空闲末值，特别是阶跃增长和非单调变化。
- `diagnostic` 表示短测，`measured` 表示取得测量数据，`review` 表示存在增长信号或覆盖缺口，`failed` 表示测试中断。还需结合实际截图、IME、任务切换器、鼠标透传、捕获和焦点验证独立判定 M1。

## 无效计数器读数

`GpuCounters.Read` 在一次原始采集返回 `PDH_CSTATUS_INVALID_DATA` 或数组大小发生变化时，等待 16 毫秒再收集一次所有字段。第二次失败或其他错误使本轮失败。成功重采时 `samples.jsonl` 的 `gpu_retried_status` 保留第一个错误码，没有对应进程实例时数值为空。计数器服务的分项状态不合法时不累加该项。使用 `check.ps1` 注入单次错误、重复错误和不可重试错误，并核对本会话 DWM 的实际计数器。参见 [PDH 错误代码](https://learn.microsoft.com/en-us/windows/win32/perfctrs/pdh-error-codes) 和 [格式化计数器数组](https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhgetformattedcounterarrayw)。

## 设备创建分段对照

仅用于 Windows x64 的原生计时。用当前工作树的同版探针，串行执行下列命令。

~~~powershell
cargo build --offline --locked --release -p lexift-platform --features native-tests --example graphics_cost --target-dir target/platform-check
pwsh -NoProfile -File scripts/lifecycle/graphics.ps1 -Cycles 10 -PauseMs 700
~~~

[设备对照程序](../../crates/platform/examples/graphics_cost.rs)不创建窗口、不读取桌面。依次采用全部释放、仅保留 DXGI 工厂、仅保留适配器、保留无渲染内容的设备和[清理内部缓冲区](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_3/nf-dxgi1_3-idxgidevice3-trim)后保留设备五种条件。轮换顺序，等待后采样专用及共享显存、进程私有内存和线程等数据，再独立创建一套设备。输出记录工厂创建、枚举首个适配器及查询描述、创建设备和释放的微秒数，保存在 `target/lifecycle/<UTC>`。退回其他适配器的样本标记失败。所有保留条件仅为进程内开销对照，不改变正式版的图形会话策略。探针不测 UIA、交换链、真实输入和后续渲染时间。

额外传入 `-Adapters` 后，按系统顺序、[低功耗优先和高性能优先](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_6/nf-dxgi1_6-idxgifactory6-enumadapterbygpupreference)及 [WARP](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgifactory4-enumwarpadapter) 轮换创建设备。每轮都完整释放，再等待同样时长后采样。只记录顺序、是否与默认适配器相同和是否为软件设备，不保存驱动名称或设备标识。该测试不更改任何系统图形首选项，也不据此直接切换产品后端。

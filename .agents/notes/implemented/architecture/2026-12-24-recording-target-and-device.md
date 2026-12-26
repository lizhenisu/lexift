# Agent Note: 录制设备选择和末帧来源

Status: implemented

## Problem

[录制对照](../../../work/media-results.md)显示，准备时间的最大单项是硬件设备创建。校验媒体格式与准备设备可以[并行](2026-12-24-recording-parallel-preparation.md)，但创建采集目标和打开写入器仍在开始后相继执行。另外，最后一次显示更新可能晚于旧采集会话的关闭通知，单看时间戳和帧数不能发现末帧内容过早的问题。

## Decision

[设备](../../../../crates/recorder/src/windows/capture.rs)使用 [DXGI 低功耗顺序](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_6/nf-dxgi1_6-idxgifactory6-enumadapterbygpupreference)中的首个本地硬件，最多检查 32 个候选。排除软件和远程候选。选择不可用时使用隐式硬件。显式设备创建按 [D3D11CreateDevice](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-d3d11createdevice) 的要求配合 `D3D_DRIVER_TYPE_UNKNOWN`。若显式设备、WinRT 桥接或暂存纹理创建失败，释放本次接口后仅重试一次默认硬件。选定适配器后才允许响应用户的目标绑定。创建设备与明确开始后的目标绑定可以[并行](2026-12-26-recording-device-readiness.md)。设备必须在取帧授权前成功建立。指定适配器的测试仍严禁自动回退，软件路径只存在于[隔离测试](../../../../scripts/recorder/legacy/README.md)。

工具条准备期间没有采集目标。用户开始后，[主进程](../../../../crates/recorder/src/windows/job.rs)复核遮挡排除和音源准备，再请求绑定，同时打开文件写入器。绑定只获得目标，不创建帧池、会话或订阅。写入器建立并核实设备就绪后再次核对排除窗口，再由[工作进程](../../../../crates/recorder/src/windows/bridge.rs)接受时间戳晚于绑定指令的首次取帧许可。拒绝重复绑定、过期许可和绑定后直接结束。失败时销毁该进程，重试、恢复和暂停后结束均可在新工作进程按原有授权路径直接创建目标。

首次取帧和从暂停恢复时，初始 GPU 读回可能已经落后于合成器。工作进程持有共享图像槽时，如果第一份候选图像比当前时钟早超过 1/60 秒，则至多再调用一次非阻塞的[帧池读取](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.direct3d11captureframepool.trygetnextframe)。沿用同一授权和尺寸检查，只有严格更新的来源时间才能替换原图。没有新帧时保留已经取得的静止图，读取失败时放弃尚未交付的帧。第一帧仍采用实际来源时间作为媒体起点。之后的常规帧、重建和结束不走二次读取。此策略不增加帧池或跨进程槽位，也不预先假定来源一定会继续刷新。

连续采集结束后，先关闭活动会话、帧池和订阅。[合成等待](../../../../crates/recorder/src/windows/bridge/transition.rs)从系统目录动态解析 [DCompositionWaitForCompositorClock](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-dcompositionwaitforcompositorclock)，三次成功信号共享 100 ms 预算。条件不满足或接口不可用则重新获取目标。复用范围最多是同一会话的目标对象，不跨暂停、不跨工作进程、不跨请求。每次都复验显示器身份、边界和目标尺寸，另建独立帧池、会话和通知。原有呈现屏障、结束许可和采集时间戳检查均保留。等待和重新取得目标不延长成片时钟。

## Alternatives considered

**始终使用隐式优先设备。** 本机多适配器对照中，等待时间主要来自设备初始化。让设备跟随显示器归属时，准备耗时的总体 P95 也高于低功耗顺序。

**始终使用软件设备。** 小尺寸试验降低了部分成本，但高分辨率的处理器开销更大。保留软件路径作为独立校验手段。

**仅重置旧帧池，或直接为原目标另开会话。** 两种试验都出现画面编号未到达最终状态的短片，虽然容器、帧数和时间戳通过。停止操作保留独立的新采集会话。

**从通知到达时开始计时。** 这会把图形读回时间扣除在外，使视频、声源采样时刻和已显示图像的实际来源分离。保留源帧时钟及原有暂停、结束规则。

**提前打开采集流。** 工具条和倒计时阶段没有用户授予的帧许可。此时只做设备准备，绑定与首次取帧各有独立边界。

## Consequences

低功耗顺序可能与显示器归属不同，机器间可能有不同的跨适配器传输成本。合成等待是由本机失败重现和逐帧验证支持的时序策略，不保证其他驱动的内部清理顺序。系统 API 缺失、显示器熄灭、硬件切换和驱动故障需分别验证。只认可受控来源中实际解码出的最终编号、内容和时基，按尺寸、DPI、帧率及画质单列结果。不得用合成窗口的通过代替物理显示器来源、真实指针和安装版验收。

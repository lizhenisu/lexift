# F-06 首次搜索视觉对照

独立诊断只回答一个问题。受控面板首行已经和最终结果完全相同时，UIA 结果读取是否已经返回。这里记录的是 Windows Graphics Capture（WGC）交付的窗口帧，不测屏幕实际发光时刻。原有 [驻留验收](README.md)、[查询与点击流程](exercise.ps1)、50 ms 目标和原始样本均不变。

## 需要解释的样本

R82 的 `target/resident/20261223T154919.9795851Z` 在 120 DPI 只包含一次首开。首次搜索读取两次输入框、一次结果树。输入到值、到结果、到 DWM 同步分别是 17.35、49.99、53.48 ms。第一次结果树读取所在的区间占 32.64 ms，后续相同结果的独立读取是 3.39 ms。相同二进制的 `155130.2120793Z` 启用快照读取，首次三个时间点为 10.62、28.87、31.12 ms，独立普通树重读为 11.67 ms。两个单样本均不能确定因果关系。

[输入脚本](../appearance/Desktop.cs) 逐个发送五个字符。[Windows 字符处理](../../third_party/gpui-pre-windows/src/events.rs) 交给输入框，变化通知触发 [sync_query](../../crates/panel/src/lib.rs)。对变化后的查询才进行[同步元数据匹配](../../crates/commands/src/search.rs)，并请求刷新。[窗口观察者](../../crates/app/src/desktop/windows.rs) 在内容高度变化时按物理坐标调整面板。[渲染器](../../third_party/gpui-pre-d3d11/src/directx_renderer.rs) 在容量足够时复用面板视口。另一方面，常规 [Read-Controls](../appearance/automation.ps1) 首次调用也要取得 UIA 树、遍历节点并执行不同控件的映射和坐标换算。原计时区间包含双方等待及脚本执行，不能把差值当作纯搜索或 DXGI 重建时间。

## 运行

使用 x64 Windows、PowerShell 7.4 以上、Visual Studio x64 开发者环境和带 C++/WinRT 的本地 Windows SDK。使用与当前根目录匹配、已确认 SHA256 的 native-tests 测试程序。每次调用新开观察进程和应用进程。独占前台，保持原有 96、120 DPI 两屏。所有编译中间文件和 DLL 留在 `target/first-paint`。不下载工具或更改系统设置。

```powershell
pwsh -NoProfile -File scripts/resident/first-paint.ps1 -Task Check
node scripts/resident/first-paint.mjs --check
$build = @(pwsh -NoProfile -File scripts/resident/first-paint.ps1 -Task Build)
if ($LASTEXITCODE) {throw 'Build failed'}
$helper = ($build[-1] | ConvertFrom-Json).helper_sha256
$common = @('-NoProfile','-File','scripts/resident/first-paint.ps1',
    '-Binary','target/m10/lexift-next-round82.exe',
    '-AppSha256','F39D944EC385CCD639B0D6AF072BA643BDE941A913086573D1FFD3E327E80018')
pwsh @common -Task Original -Dpi 120
pwsh @common -Task Paired -Dpi 120 -HelperSha256 $helper
pwsh @common -Task Quiet -Dpi 120 -HelperSha256 $helper
```

另用 `-Dpi 96` 复测。跨轮交换三个模式的顺序。每个证据目录名都在控制台显示。把各次的纯 UTC 目录名收进 `$ids`，执行 `node scripts/resident/first-paint.mjs @ids`。检查器不混用不同摘要、线程单元或重复配置。按 DPI 和模式分别统计，失败另计。少于 20 个有效样本时不报 P95。结果仅为诊断记录。

| 模式 | 输入前 | 输入后 |
| --- | --- | --- |
| Original | 不加载捕获 DLL，直接调用原 Open-ResidentPanel | 原输入、值、结果及 DWM 测量，保留普通复读 |
| Paired | 输入框就绪后启动 WGC，取得未筛选的窗口帧 | 发送 theme，立即执行原 UIA 条件与 DWM 同步，独立核对实际结果帧 |
| Quiet | 同 Paired | 最后一个字符发出后至少 180 ms 不调用 UIA，随后验证同一结果。这一段延迟不计作搜索表现 |

### 证据与边界

- [启动脚本](first-paint.ps1) 和 [托管桥接](FirstPaint.cs) 只接受自己启动的已锁定测试程序、空白独立配置、前台面板和同一次显示器定位。原始输入和结果条件逐项核对，采样后复查。没有切换主题、读取系统剪贴板或访问外部窗口正文。
- [采样线程](FirstPaint.cpp) 在独立 MTA 上用 CreateForWindow 绑定给定进程句柄、PID、线程和 HWND。拒绝子窗口、弹出窗口、移动、失焦、遮挡及异常 DPI。以完整顶层窗口枚举核对面板存在和弹出窗归属，检查上方窗口的几何、可见性和遮挡，不读取外部名称和正文。不使用屏幕 DC 或监视器采集，不采光标。窗口纹理由系统提供，复制到 CPU 的区域仅为首行内部横向 22 至 248 DIP、纵向 80 至 112 DIP。该范围必须落入实际的主题命令行。最多保留 256 份短时样本，使用后清零，不保存像素、文字、图像摘要或绝对时钟。
- 最后一次发送完成后只接受 568 × 176 DIP 的最终尺寸，两个独立重启的同 HWND 参考必须逐字节相同。图标区和标题区相对未筛选画面各至少 8 和 64 个像素有明显差异。测量期必须出现与参考完全相同的结果行，匹配后不得回退。过早匹配、空帧、时钟乱序和身份异常均拒绝。
- `first.json` 记录字段和结果读取次数、UIA 计时及独立复读。`frames.json` 另记建链耗时、首个合格尺寸、匹配帧的 SystemRelativeTime、实际取到帧和 CPU 复制完成的时刻。全部相对时间按同一 QPC 折算。窗口帧的合成时间戳可能晚于取到缓冲区的时间。保留有符号的 `received_minus_frame_ms`，用 `capture_offset_abs_max_ms` 复核全段的最大偏差。与[录像预览](../recorder/visible.py)相同，两种时钟的差距须在 150 毫秒内。只有二者均在发完字符后且在取样结束前的匹配帧才有效，首次基准时间戳到达后才开始输入。若 `result_minus_frame_ms` 为正，只能说明该匹配帧时间戳早于 UIA 返回。负数也保留。帧队列可能漏过更早画面，额外建链延迟、GPU 负载和采集本身也能改变结果。此处只核对结果行，不能据此断言最后一个字形的上屏时间。
- 失败保留 `failure.json` 和已取得的数字。原生阶段 10 至 16 和 41 至 55 涉及身份、几何、焦点、遮挡、时钟和等待。20 至 29 为 WGC、设备、内容尺寸或取样。30 至 36 为时间顺序、稳定参考、预期差异、持续匹配或样本上限。37 表示其它系统调用异常。未通过的采样不能用 UIA 值、窗口高度或另一次较快样本补齐。

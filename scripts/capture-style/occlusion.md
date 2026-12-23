# 多窗口可见部分与拖框像素

此检查服务于 [S-20](../../.agents/work/parity/05-screenshot.md)。旧版参考为 `v0.0.1-rc.18` 中的 `devdoc/releases/screenshot-multi-window.md` 与 `domain/screenshot_windows.rs`。用户入口、真实色卡换色和区域回放使用[独立的应用交互测试](README.md)。本项直接运行 [Windows 探针](../../crates/desktop-capture/examples/occlusion_probe.rs)，验证枚举、冻结、可见性、像素与错误恢复。

## 操作方式

1. 在新版根目录用 PowerShell 7.4 或更高版本执行 `pwsh -NoProfile -File scripts/capture-style/occlusion.ps1 -Task Check`。这一步不启动测试窗口。
2. 执行 `pwsh -NoProfile -File scripts/capture-style/occlusion.ps1 -Task Build`。需要 Windows MSVC、可用的本地 Rust 依赖和 Python 3。只编译 Release 测试例程及依赖，使用 `native-tests`、独立 Cargo 目标目录和两个编译任务。检查严格 Clippy、例程及桌面采集库测试。保留输出的可执行文件 SHA256 和嵌入清单摘要。
3. 准备恰好两块 96 和 120 DPI、各至少 1024 × 600 的测试显示器。安排独占时段并避免其他前台操作。执行 `pwsh -NoProfile -File scripts/capture-style/occlusion.ps1 -Task Desktop -Sha256 $digest`，其中 `$digest` 是上一步输出的 64 位大写 SHA256 十六进制串。测试窗口关闭前应让其保持可见。脚本只使用哈希匹配的例程副本，不接受任意程序路径、源 HWND 或其他应用的进程号。
4. 证据在 `target/m10/style/occlusion` 下各自新建的随机目录内，失败时不覆盖。用 `python -I -B scripts/capture-style/occlusion.py --verify $token $digest` 独立复核受控 PNG 与事件顺序，`$token` 为目录名。复核器只接受 32 位小写十六进制目录名和固定的证据文件。

## 两种来源

- **窗口元数据**。子进程在每个屏幕创建八个固定颜色的顶层 HWND，包括完全不透明窗口、完全被遮挡的小窗、半透明窗口、有内孔的工具窗、远处悬浮层和零透明度窗口。两屏共 18 次物理点命中必须指向正确对象。顶层窗口在前时，标准客户区守卫必须拒绝冻结。随后把两个自有不透明色卡客户区移到前面。产品的枚举器只对刚才的子进程取得位置、层级及形状，其他进程不提供图层数据。
- **像素**。平台层只允许打开已经登记的两个自有窗口的客户区 DC。首先在每个客户区内部用相同位置和颜色创建子 HWND。Windows 8 起可以使用[分层子窗口](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setlayeredwindowattributes)，例程[声明兼容的 Windows 版本](https://learn.microsoft.com/en-us/windows/win32/winmsg/using-windows#using-layered-windows)。清单只链接到此例程。若客户区 BitBlt 完整包含分层子窗口的混合颜色，记录 `child-client`。若窗口创建或设置透明度失败，或底层驱动省略分层子窗口，则记录具体原因，保留能读取的子窗口样本，用 GDI 在同一受控客户区混合同样的固定颜色并记录 `gdi-composite`。此路径仍使用真实的 HWND 元数据，但不能作为实际分层子窗口颜色通过的证据。两种模式都不读取桌面 DC，均不声称采集了外部应用的实际桌面合成。

## 判定

- 核对冻结前后窗口布局、近处工具窗内孔、完全遮挡和不可选择层。冻结后移动真实前窗，旧候选必须过期。按旧帧点击后窗、加入前窗、再减去前窗，检查被遮挡处的四通道都为零，最后恢复初值。直接拖框时必须保留背景、前窗、有孔工具窗和半透明颜色。
- 非相交的可选窗口交换顺序、远处悬浮层平移，不改变已有像素归属。相交窗口换序、近处悬浮层移动或前窗移动，必须判为不稳定。真实定时器令近处悬浮层移动，至多尝试六次。至少一次冻结前后的矛盾须触发无可靠图层，停止运动后恢复。结束时两个窗口组都应销毁，失效身份不能继续授权。
- [独立检查器](occlusion.py)依据固定局部坐标逐点计算颜色和归属。只有半透明矩形内部允许 RGB 各通道最多一个色阶的舍入差，Alpha 和其他像素精确比较。透明度为零的整窗不应成为可选对象，也不遮住底下的窗口。
- 若存在可取样的双屏缺口，额外校验 104 × 84 的实际跨屏拖框。只记录相交部分的局部坐标，不记录用户显示器名称或全局位置。缺口为零时不计为实测。例程另有负坐标和缺失象限的纯内存测试，实际布局不满足条件时仍要注明环境未覆盖。

## 逐路核对分层窗口和实际选区

普通版本在 [freeze/windows.rs](../../crates/platform/src/freeze/windows.rs) 读取桌面 DC，使用 `SRCCOPY | CAPTUREBLT`。原生测试编译时只允许读取登记的自有客户区，使用 `SRCCOPY`。两条路径的来源和操作标志不同。原始 [S-20 记录](../../.agents/work/style-save-results.md) 保留了客户区漏掉半透明子窗全部 16,008 个像素的实测。该失败本身不能判定生产桌面采集的结果。

在上述独立 Build 后，按下列命令分别运行。每次新建证据目录，分别记录各路结果及退出码。任一路原始样本失败或缺失都会使对应的综合检查失败，仍须保留首次结果。

```powershell
python -I -B scripts/capture-style/test_occlusion.py
pwsh -NoProfile -File scripts/capture-style/occlusion.ps1 -Task LayerPair -Sha256 $digest
pwsh -NoProfile -File scripts/capture-style/occlusion.ps1 -Task LayerScene -Sha256 $digest
```

- `LayerPair` 保持客户区 BitBlt 和 WGC 的两个原始判据。直接用 `python -I -B scripts/capture-style/occlusion.py --layer-pair $token $digest` 能复核原有报告。
- `LayerScene` 逐个核对父卡和八个子窗的 HWND、PID、线程、类别、子类回调、层级、范围和透明度。只允许同一线程刚创建的 960 × 504 父窗。WGC 用 `CreateForWindow` 且关闭光标。PrintWindow 使用 `PW_CLIENTONLY | PW_RENDERFULLCONTENT` 和单独的内存 DC，窗口只响应自己的单色绘制，层级与混合交给 Windows。两路都严格截取相同的 460 × 240 物理区域，禁止取显示器或外部窗口的像素，也不启用备用合成。
- 原始像素逐一核对。受控不透明父卡的 GDI DIB 只有 BGR 有定义，导出时第四通道设为 255。WGC 保留实际 Alpha。未知颜色只留计数，已确认的纯漏层差异保留独立样本。任一缺失、不同或不可用的读回禁止生成该路选区成品，不得复用另一条路径的图片。
- 前后两次采集确认受控顶层窗口的 14 条实际几何记录完全一致，再把每份合格的原始像素按同一物理位置传入产品的 `Frozen`、`Selection` 和 `clip_pixels`。独立解码后窗、加前窗、移除前窗及拖框，精确核对所有 RGBA，四个可见像素数必须是 40,648、81,088、40,648 和 110,400。拖框 SHA256 必须等于这一路原始样本的像素摘要。另检查旧窗口失效、重叠与非重叠换序、近远浮层移位、快照不一致后恢复。跨屏缺口仍只使用两张受控不透明全屏卡片，不计入分层子窗口实测。
- 用 `python -I -B scripts/capture-style/occlusion.py --layer-scene $token $digest` 重算 `proof.json` 中的 `wgc_matched`、`print_matched` 和每屏各路的原始错误数、像素摘要及选区结果。该命令只校验并输出报告，实机脚本另外要求两个结果都为真。两路结果均只适用于自建父窗和子窗，不覆盖真实显示器合成或独立顶层窗口的最终像素。

### 验证父卡的附属窗口

绘制前和读回后都检查受控窗口的进程、线程、样式、子层和层级。[父卡保护](../../crates/desktop-capture/examples/occlusion_probe/pair.rs)按直接所有者关系检查所有顶层窗口。[GetWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindow) 的 GW_ENABLEDPOPUP 在本机可能返回空值，须另有一次成功的 [EnumWindows](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumwindows) 完整枚举，即使隐藏或禁用的附属窗也拒绝。开始取帧前主动创建本进程零尺寸隐藏附属窗口，确认它能被识别、拒绝及销毁。不读取其他窗口的名称、内容或图像。

首轮加强检查时发现纯色卡窗口拥有本线程的默认 IME 窗口。只有 LayerPair 与 LayerScene 的非交互色卡主线程在创建首个顶层窗之前调用 [ImmDisableIME](https://learn.microsoft.com/en-us/windows/win32/api/imm/nf-imm-immdisableime) 指定本线程，失败则终止。不改变其它线程、普通用户输入、正式应用或长截图的输入法环境。保留附属窗口身份检查。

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

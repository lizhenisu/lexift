# M1 窗口、输入与 Windows Shell 实测

在解锁的 Windows 11 x64 双屏桌面执行。需要 PowerShell 7.4 及以上版本、系统 Windows PowerShell 5.1、英语 OCR 语言包、100% 与 125% 两种缩放和中文拼音模式。已验证的输入法为 WeType，首选词应能将拼音转换为指定夹具文本。其他输入法的候选窗口可能需要额外适配。测试期间独占键盘、鼠标和前台，请勿与其他桌面脚本并行运行。

```powershell
cargo build --release --locked -p lexift-next
pwsh -NoProfile -File scripts/native/check.ps1
pwsh -NoProfile -File scripts/native/verify-shell.ps1
pwsh -NoProfile -File scripts/native/verify-shell.ps1 -English
```

`check.ps1` 使用固定坐标回归首轮误计问题，不操作桌面。`verify-shell.ps1` 默认运行全部实测。可用 `-Scenario` 单独复测下列项目。带 `-Snapshot <SHA256>` 时读取 `target/native/shell/bin/<SHA256>/lexift-next.exe` 并先核对文件摘要，可在重新链接期间重复验证保留的同一构建。

| 场景 | 证据与判定 |
| --- | --- |
| Calibration | 仅校准。创建三扇指定标题的正控窗，确认切换器逐项可见，再销毁并验证消失。此模式不会运行产品。 |
| Focus | 观察实际显示及前台事件。提示不激活。将焦点从面板移至另一外部夹具后关闭面板，确认没有跳回原窗口。 |
| Input | 在两屏分别输入拼音，核对组词、真实候选窗口位置及消失、空格提交后的固定内容匹配、Esc 归还焦点。全程不用剪贴板。 |
| Dpi | 每个角色按主屏、副屏、主屏移动同一 HWND，对照实际工作区、原生边界、客户区、DPI、GPUI 缩放和视口，核对输入及焦点状态。 |
| Keyboard | 通过 UI Automation 查询名称、角色和焦点。按 Tab 和 Enter 修改语言，用 Alt+Tab 双向切换，再以真实鼠标点击另一语言。 |
| Shell | 先运行校准。在两屏创建设置、面板及提示窗，核对首个 SHOW 事件交付时与切换器检查后的样式、任务栏 UIA 按钮、真实切换器条目及关闭状态。 |

## 判读

任务栏自动隐藏时也从各屏 XAML 桥读取按钮。Windows 可以在多屏镜像同一应用的按钮，因此报告保留各任务栏原始计数，以其中最大值判定是否出现。切换器使用 Ctrl+Alt+Tab 保持显示。部分 Windows 11 版本的 UIA 只提供切换器宿主，因此脚本通过系统本地 OCR 读取真实画面，保留夹具角色、标题坐标和计数。常驻正控标题必须可见。设置缩略图的内部标题和正上方 Shell 标题会同时被读到，按标题行高和横向间距合并同一缩略图内的重复读数，保留两者坐标供复核。单独的窗口样式无法判定 Shell 条目。

每次运行独立写入 `target/native/shell/<时间戳>/report.json`。只截图自有测试窗口的无遮挡客户区并避开圆角；切换器完整画面、其他应用标题、候选词及输入正文不写入报告。输入前若前台不匹配、修饰键按下或鼠标目标被覆盖，脚本停止。中断或失败时保留目录，检查最后一项及失败位置，再单独复测受影响分组。候选窗口无法识别、被遮挡或系统条件不满足时，不得把对应项目列为通过。

## 实际产品窗口

在同一用户桌面依次运行。先用 `check.ps1` 和 `verify-shell.ps1 -Scenario Calibration` 验证量测工具，再用 `pwsh -NoProfile -File scripts/native/run-product.ps1 -Binary <测试宿主> -Sha256 <预先核对的摘要>`。只允许项目 `target/` 下含测试特性的宿主。`-Check` 仅编译观察器、校验摘要和图片发生器。实际运行需要独占前台，若有其它 Lexift Next 窗口请改在独立的测试会话运行。

- 为英语的设置、图片编辑器、图片贴图逐一创建隔离测试身份。可用 `-Roles settings`、`-Roles imageeditor` 或 `-Roles imagepin` 单独复查。每种角色先从 120 DPI 启动，然后从 96 DPI 新建。首个 SHOW 事件用指定进程的 WinEvent 监听器核对。读取每个任务栏实际条目及切换器中的已知角色。跨屏和最小化后检查页面或旋转状态，关闭后重新核对。贴图保持非激活，不能出现在两个 Shell 列表。
- 同一套观察器可用于 `scripts/recorder/host.ps1 -Desktop -Binary <测试宿主> -Language en -Dpi 120 -Edited -ShellProof`，并以 96 DPI 各运行一次。传递相同的受控宿主和录制夹具所需条件。最终预览和视频编辑共用一个工作窗口，必须只有一个预览条目。此选项独立于其他故障和计时场景。录制前和保存关闭后都不能残留条目。输出视频仍按[录制说明](../recorder/README.md)独立解码。
- 每次结果见 `target/native/product/<时间戳>/` 或该次录制目录内的 `shell.jsonl` 和 `result.json`。保留角色、窗口样式、DPI、切换器已知标题坐标和各任务栏计数，系统切换器图像与非夹具文字不落盘。首个 SHOW 属于异步事件投递证据，另查应用在显示前确定角色的代码和平台测试。没有读到已知正控或出现无法归属的标题时不能判通过。

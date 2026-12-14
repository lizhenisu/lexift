# M2 外观与面板原生验收

从仓库根目录用 64 位 PowerShell 7.4 或更高版本执行。完整测试使用 100% 与 125% 缩放的双屏 Windows 交互桌面。先退出其他测试程序，留出独占桌面时段。脚本会移动鼠标和测试窗口，使用原生键盘、指针输入。它不修改显示设置、系统主题、键盘布局或剪贴板。

```powershell
cargo build --release --locked --features native-tests -p lexift-next --bin lexift-next
pwsh -NoProfile -File scripts/appearance/check.ps1
pwsh -NoProfile -File scripts/appearance/run.ps1 -Quick
pwsh -NoProfile -File scripts/appearance/run.ps1
pwsh -NoProfile -File scripts/appearance/ime.ps1
pwsh -NoProfile -File scripts/appearance/navigation.ps1
```

M3 起使用专用 `--ui-fixture` 模式隔离配置和托盘，正式构建拒绝该参数。`check.ps1` 只校验 UIA 缓存、语言和内存中的色值计算。`-Quick` 只测首种语言、主屏、首个宽度、柔紫和湖蓝，供排查问题。可用 `-Languages en`、`-Sizes narrow` 或 `-SettingsOnly` 缩小诊断范围。默认程序为 `target/release/lexift-next.exe`，可用 `-Binary` 指定仓库内的其他 Release 构建。

`ime.ps1` 复用 [M1 的窗口检测](../native/ShellProbe.cs)，在已启用中文拼音输入的环境下分别测试两块屏幕。先对同一显示器上的独立 Win32 EDIT 控件输入相同按键，确认实际 DPI，并把提交类型记录到 `native-edit.jsonl`。再核对候选框是否出现及关闭、确认后是否仍在面板内、第二次 Enter 是否进入设置、Esc 取消组词或逐级清空和关闭、内容收缩和复原时搜索框的位置。首个 Enter 应交给当前输入法，结果要与使用相同输入法的原生控件一致。部分输入法用 Enter 提交拼音，空格确认中文候选，脚本在 `ime.jsonl` 中区分两者。它不切换输入法，候选内容不截图。

`navigation.ps1` 在同一个设置窗口内于两屏分别切换为英文再切回中文。检查标题和导航，点击左下角按钮打开面板，核对搜索框语言与焦点，再用 Esc 返回设置。最后最小化并恢复设置，验证主题和强调色未变。`navigation.jsonl` 逐项记载实际结果。

## 流程与证据

- 用专用窗口接收一次受控点击，使测试进程具备前台权限。控件和输入均限定在本次启动的进程及标题相符的窗口。检查鼠标命中、前台和修饰键后才发送输入。
- 默认启动面板，输入受控的 Unicode 查询并按 Enter 打开设置。Unicode 测试只验证文本输入和筛选，不计作中文输入法候选验证。
- 独立启动设置，使用 UI Automation 的 AutomationId、当前语言的可访问名称、控件角色、Toggle 或 SelectionItem 状态以及真实边界。操作后重新读取树。用 Tab 遍历，空格切换，保留键盘焦点和选中态截图。
- 在两屏分别检查常规与窄窗口。每种布局实测跟随系统、浅色、深色和六个强调色。通过设置中的按钮改变强调色，再按 Ctrl+K 在鼠标所在的另一屏打开面板，按下方向键和 Enter 切换明暗。验证两窗同时更新，Esc 关闭面板并返回原设置窗口。
- 截图限定在所属客户端，先插入中性底板，前后检查遮挡和位置。核实窗口背景、当前主题缩略图、色块、面板强调色、选中行混色的实际像素。元素逐个缓存时可能横跨一次切换。首读异常保留到 `transitions.jsonl`，呈现后连续两次核查全部选中状态，且六个色块都要核对外圈实际像素。像素计数和控件边界可辅助定位差异，视觉验收还要查看实际 PNG。
- 跟随系统核对当时的应用明暗偏好。未进行系统级实时切换，报告中单独标记 `real_system_change`。
- 每次执行在 `target/appearance/<UTC 时间戳>/` 新建目录。保留原始截图、`session.json`、`launch.jsonl`、`keyboard.jsonl`、`settings.jsonl`、`panel.jsonl` 和 `result.json` 或 `failure.json`。失败后使用新目录复测。

# 托盘、使用指南与快捷键恢复验收

从仓库根目录用 Windows x64 和 PowerShell 7.4 或更新版本运行。静态检查读取脚本、编译 C#，校验坐标、双语名称和冲突夹具，不打开程序或查询桌面。

```powershell
pwsh -NoProfile -File scripts/tray/check.ps1
```

实测使用带 `native-tests` 的 Release 程序，需要独占交互桌面、可用的 Explorer 通知区域及中英文系统控件。测试会移动鼠标、展开隐藏图标、向测试窗口或指定图标发送输入。其他自动化和用户操作不得同时进行。

```powershell
cargo build --release --locked --features native-tests -p lexift-next --bin lexift-next
pwsh -NoProfile -File scripts/tray/run.ps1 -Binary target/release/lexift-next.exe
pwsh -NoProfile -File scripts/tray/run.ps1 -Binary target/release/lexift-next.exe -ExerciseKeys -StressCycles 20
pwsh -NoProfile -File scripts/tray/run.ps1 -Binary target/release/lexift-next.exe -Conflict
pwsh -NoProfile -File scripts/tray/run.ps1 -Binary target/release/lexift-next.exe -Conflict -AlternateKey
```

默认先英文后简体中文。可以指定 `-Languages zh` 做单语言诊断，或指定 `-Rounds 5` 在每种语言中连续测试面板与设置。每种语言都启动独立子进程，使用 `--test-profile` 和唯一标识，配置与历史保留在 `target/m3/profiles/<id>/`。正式程序拒绝此测试参数。

## 断言

- 首次提示具有工具窗和不激活样式，保留原前台，约五秒自行消失，写入已显示标记，后台进程和托盘宿主继续存活。
- 只操作测试进程注册的通知图标。交叉核对宿主线程、图标 ID、Explorer 窗口、UI Automation 按钮与真实指针落点。连续三次位置稳定后复查目标。隐藏图标通过 Explorer 的中英文无障碍按钮展开，找不到时停止。
- 单击图标和右键菜单首项分别打开面板，输入对应语言的受控查询，核对输入框值。首次 Esc 清空，第二次关闭。该步骤没有覆盖拼音候选与组词。
- 鼠标右键、Shift+F10 打开 GPUI Kit 菜单。核对进程、窗口角色、工作区、14 个初始命令的无障碍名称与实际按键、行边界和鼠标命中。当前可用命令随贴图状态变化。系统图形恢复失败时另有原生菜单回退，本套件不把回退计为 GPUI Kit 菜单通过。
- 从后台直达指南，再打开设置，在同一窗口内切换。每次核对导航、指南按钮、`guide-key` 与实际启用的面板组合键。失效时隐藏组合键并显示恢复途径。通过「管理快捷键」进入快捷键页，核对注册状态。
- `-ExerciseKeys` 检查 Win+B、菜单键、上下循环、Home、End、Space、Esc、外点与唯一首字符执行和同名首字符循环。前台转给受控窗口后不得抢回。中文首字符由 Unicode 输入，不等同于输入法组合。附加 `-StressCycles 20` 后每语言再分别开关 20 轮鼠标菜单和 20 轮键盘菜单。按真实通知图标所在的显示器统计。脚本仅收起由本次测试展开并再次核对身份的溢出面板。
- 英文通过键盘、中文通过鼠标选择退出，要求进程在六秒内正常退出。脚本只对本次启动的失败子进程执行兜底终止。

## 快捷键冲突

`-Conflict` 在启动前临时注册 Alt+Space。如果已有其他程序持有，改用 Ctrl+Alt+Shift 与 F24 至 F20 中可注册的首个组合，写入全新测试配置。检查首次提示、托盘不显示失效组合、设置中正确的冲突文案和重试按钮。释放测试注册并点击重试后，核对启用状态、冲突提示消失、同键二次注册被拒、托盘重新显示快捷键。应用退出后再次注册并立刻释放，证明系统回收该键。脚本不向未知快捷键所有者发送输入。实际全局按键唤起由独立原生测试验证。

`-Conflict -AlternateKey` 主动使用上述非默认组合，确认指南与托盘都会显示本次实际恢复的快捷键。每种语言只在第一轮重试，后续轮次检验已恢复的状态。

## 证据

每次运行在 `target/tray/<UTC 时间戳>/` 新建目录。保留二进制哈希和系统构建号、`events.jsonl`、`result.json` 或 `failure.json`。截图只保存本次子进程的提示、菜单与指南客户区。UIA 就绪后先放置中性底板，等待 350 ms 和一次 DWM 同步，核对底板覆盖范围与窗口层次，再通过[共享采集逻辑](../appearance/automation.ps1)检查采集前后的遮挡。若有遮挡或底板不完整，记录 `occluded` 或 `backdrop` 并跳过该截图。用 `tip_images` 和 `guide_images` 核对数量，人工查看两种语言的 `*-tip.png`、`*-menu-*.png`、`*-guide.png`、`*-conflict-tip.png` 及 `*-inactive-guide.png` 完成视觉验收。测试通过只代表本次所选交互路径，图像审阅和未覆盖环境单独记录。

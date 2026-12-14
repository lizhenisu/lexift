# 翻译平台层 Windows 原生回归

[运行入口](run.ps1) 构建 [Release 原生夹具](../../crates/platform/examples/translation_platform.rs)，不启动正式应用。每次记录在 `target/m8/translation-platform-<UTC>/results.jsonl`，只写测试项目、结论、音频样本数及夹具 SHA256。

## 运行

在仓库根目录使用 64 位 PowerShell 7.4 及以上版本。默认 Check 仅构建，Desktop 和 All 要独占桌面。默认逐一检查 96 和 120 DPI。单屏可传 `-Dpi 96` 或 `-Dpi 120`，其余显示环境单列未覆盖。

```powershell
pwsh -NoProfile -File scripts/translation-platform/run.ps1
pwsh -NoProfile -File scripts/translation-platform/run.ps1 -Mode Audio
pwsh -NoProfile -File scripts/translation-platform/run.ps1 -Mode Desktop
pwsh -NoProfile -File scripts/translation-platform/run.ps1 -Mode All
```

- Audio 在持有 `native-tests` 的进程中执行。WinRT 只将合成结果送入内存读取器，独立检查 RIFF、PCM16 与波形变化。SAPI 必须成功绑定 SpMemoryStream，回读并核对输出对象身份后方可合成。无扬声器播放，无音量操作，不落盘。没有指定语言包记为 `unavailable`，不算该语言通过。
- Desktop 每轮新建独立 [EDIT 进程](../context/edit-owner.ps1)。读取前验证焦点、PID、HWND、类名、DPI，读取后再次检查。比较合成原文并检查所有矩形都落在该控件的物理范围内。平台观察器只接收本次标记的合成鼠标输入。点击前检查目标归属和指针位置，结束时仅在指针仍停在预期位置时还原。向自建输入框发送定向 WM_CHAR，不注入键盘或打开剪贴板。
- 两个独立消息线程竞争注册 Ctrl+Alt+Shift+F21、F22、F23，核对错误码 1409、旧键保留、候选预占、回滚、更换与释放。预占失败即退出，不尝试解除其他进程的注册。

## 平台约束

正式版仅在控制器明确启用划词助手时创建 `SelectionMonitor`。鼠标回调不读选区，不阻断输入。专用线程收集必要的按下、松开和合并后的移动通知，解析线程核对跨进程目标。观察器停止后释放钩子与待派发消息。悬浮窗关闭监听和手势监听各自独立。未固定的窗持有 `watch_dismissal()`，固定后应释放。工具条失活或关闭应取消外层 UIA 请求并忽略迟到反馈。

`read_with_bounds()` 在独立 UIA 辅助进程里启用逐显示器 DPI 感知，核对原前台和焦点身份。超过 256 个选区矩形时使用保守包围盒。几何值缺失、目标失效、空间不够时不覆盖原始选区。普通读取及主动复制的限制见[选区说明](../../crates/platform/selection.md)。

仅 `native-tests` 提供以下两项互斥的单次设置。测试进程启动时在建立快捷键和助手前调用。

- `restrict_selection_for_test(pid)` 配合 Desktop.cs 的零附加标记 SendInput。
- `restrict_pointer_for_test(marker, pid)` 仅接受指定非零附加标记的合成鼠标。本夹具使用 31 位非零值。

未授权时，测试版拒绝启动划词助手、带矩形的读取和外部功能快捷键派发。应用自身前台仍可运行手动入口。限制设置后，窗口采样和普通 UIA 请求也只允许指定存活进程。只保留可同步的进程句柄防止 PID 回收后误读。早期独立 M5/M6 显式普通读取夹具仍可按原约定运行。UIA 读取范围取决于实际调用的入口，测试副本必须受控启动。

## 2026-12-14 实测记录

表中 UTC 时间对应该日 `target/m8/translation-platform-20261214T<时间>Z`。

| UTC | 状态与处理 |
| --- | --- |
| 144405.7031225 | 两种内存语音路径初次通过。 |
| 144414.1316638 | 外部 EDIT 初始化阶段失败。窗口启动参数改为只隐藏控制台，允许受控 EDIT 首次显示，另保留后续启动错误类别。 |
| 144438.5540410 | 96 DPI 的外部点击未被夹具识别。原 64 位标记改为 31 位非零标记，继续要求准确匹配且为合成输入。 |
| 144459.5675207 | 96 DPI 通过，120 DPI 的 UIA 矩形和实际窗口不一致。辅助进程先于主事件循环创建，改为在读取矩形前显式启用 PMv2。 |
| 144517.5525301 | 120 DPI 的实际物理矩形、窗口、手势和注册用例通过。 |
| 144530.4849102 | 双屏和音频合并复测通过。 |
| 144833.8169945 | 加入 PID 守护和前台复核后的 All 再次通过，含未授权拒绝与二次设置拒绝。 |

最后一次 All 的测试夹具 SHA256 为 `F817DD440508E7E6FD1537B96D5D5D43D2C1DFDFAC9E97E5DDE2E7ECA24FEE4F`。自动模式中，美式英语经桌面 SAPI 验出 82,011 个样本，简体中文经 WinRT 验出 42,000 个样本。强制 SAPI 模式中，英语和中文分别为 82,011 和 57,862。两种模式的无匹配语言和合成取消均通过。另有 26 项平台定向 Release 测试通过，包括无窗口自建子进程退出后拒绝访问。普通和全特性构建均通过平台严格 Clippy。

两屏均验证了真实外部 EDIT、工具条保持焦点、选区避让、翻译窗被动显示、首次点击编辑、显式激活、置顶切换、前台变化与点击关闭、八向 WM_NCHITTEST、最小尺寸、合成拖选、观察器销毁和重开。

未覆盖 GPUI 实际界面、系统热键真实触发、实际拖动和八向拉伸、浏览器与其他应用的矩形、系统菜单、复杂输入法、音频硬件播放以及非 Windows。以上仍需对应集成验收。

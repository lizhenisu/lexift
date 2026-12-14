# Windows 选区读取和主动获取

[selection](src/selection/mod.rs) 持有非拥有式窗口身份。应用控制器负责窗口实例、面板会话和请求是否仍然有效，剪贴板层负责备份、版本、归属与恢复。

## 普通唤出

1. 创建面板前调用 `SelectionTarget::capture(source)`。仅保留前台 HWND、焦点 HWND、进程与线程 ID。不同进程的子窗口、当前应用、不可见或已禁用的目标均不采纳。焦点通过 [GetGUIThreadInfo](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguithreadinfo) 查询。
2. 在有界后台任务中调用 `read()`。私有辅助进程先验证父进程、可执行文件和标准输入输出管道两端的进程身份。未通过验证的 `--selection-worker` 调用静默结束。请求只有身份与操作类型，成功的正文只经过匿名管道。错误不携带正文、标题、路径或提供程序消息。
3. 每次最多两个读取进程，超额直接返回 `Busy`。每个工作进程都收到单次请求。独立的 Windows Job 限定进程提交内存为 256 MiB，父进程关闭 Job 时终止子进程。通信期限为 800 ms，进程调度和销毁可能使观测值稍长。没有常驻读取进程。
4. 辅助进程在不持有窗口的 [COM MTA 线程](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading) 上，先解析原应用根窗口，再定位原焦点控件。使用 CUIAutomation8，在系统没有新类时回退到 CUIAutomation。读取前检查窗口、进程、控件归属、启用状态与密码属性。只读取 TextPattern 的选中范围。不会访问剪贴板、聚焦其他应用或发送复制指令。
5. 最多 32 段选区，合并后最多 65,536 个 UTF-16 单元。段间换行也计入上限。调用 [GetText](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextrange-gettext) 时额外请求两个单元，超出即整次拒绝。保留原有空白，空范围返回 `Ok(None)`。损坏的 UTF-16、内嵌 NUL 和部分读取失败都不能产生可执行的结果。

### Chromium

限定原始 Chrome 小部件根窗口及其内容宿主。部分提供程序在首次查询根节点后才挂接虚拟文档。只从该根节点查询 Document，最多六轮，每次间隔 40 ms。超过 12 个候选、有效文档不唯一、密码节点、窗口身份改变或文档脱离根节点时拒绝。有效文档须同进程、可见、启用且边界与根窗口相交。读取前沿原始 UIA 树验证文档和选区包含节点的归属及密码保护，读取后再次核对文档身份。此路径不用于主动复制。

## 用户主动获取

正常面板打开不会触发这条路径。用户主动请求、按键释放且完整备份成功后，控制器以原面板调用 `prepare_copy`。返回的一次性 `CopyTarget` 只允许后续请求面向已捕获的原控件。控制器可先保留 `return_guard()`，再将请求移交后台。

- `request(&backup, expected)` 在开始、切换焦点前、等待原焦点恢复时和最终传输前检查备份版本、最后输入时刻及修饰键和鼠标按键。用户抢入、原面板失效、先前目标变化、恢复焦点遭拒或备份失效都会终止。不会附加输入队列或反复争抢前台。
- 标准 EDIT 与 RichEdit 同时核对密码样式、密码字符、UIA 状态与实际选择。打包的 EM_GETSEL 坐标超出 16 位可判定范围时保守拒绝，不读取整个文档。非标准 Edit 或 Document 须具有与原焦点相同的独立 HWND，明确支持非密码属性，并且具有唯一、非空且属于它自身的选区。通过 [GetCurrentPropertyValueEx](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-getcurrentpropertyvalueex) 排除提供程序未实现属性时的默认值，使用 [CompareEndpoints](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextrange-compareendpoints) 校验非空选区。激活后必须重新确认 UIA 键盘焦点和保护状态。
- 只向目标控件发送一次定向 WM_COPY。没有面向系统的 Ctrl+C 注入。调用失败且无法确认结果时返回 `CopyUnconfirmed`，调用层必须继续观察版本和归属，避免第二次发送。返回成功仅表示消息已完成，不能代替剪贴板结果校验。
- 归还前台由窗口控制器决定。核对窗口与会话后立即检查 `CopyReturn::can_return()`。原面板仍可用、原应用及其控件仍持有焦点、且没有后续用户输入时才可尝试一次。该检查本身不会激活窗口。

## 测试与覆盖边界

在仓库根目录用 64 位 PowerShell 7.4 或更新版本运行。构建脚本链接同一 Cargo 工作区编译的 Release 平台库。运行命令需独占桌面，只有 `-TransportOnly` 无需桌面。证据位于 `target/m5/selection-<UTC>/cases.jsonl`。

```powershell
pwsh -NoProfile -File scripts/selection/build.ps1
pwsh -NoProfile -File scripts/selection/run.ps1 -TransportOnly
pwsh -NoProfile -File scripts/selection/run.ps1
```

夹具只访问自行启动的原生窗口和合成内容。主动获取通过固定计数终端验证，备份许可和传输完成状态为受控替身，不能触发真实 WM_COPY。测试构建在实际请求入口及实际传输前另行核对已授权的进程和焦点 HWND。真实剪贴板备份、写入、竞争与恢复由单独的受控集成测试覆盖。

2026-12-14 的原生证据如下。

| 运行目录 | 观察和结论 |
| --- | --- |
| `selection-20261214T115950.3375383Z` | 首次普通选区超时。测试端改用等待窗口消息唤醒，减少定时休眠带来的跨进程消息延迟。 |
| `selection-20261214T120100.0662915Z` | 旧 UIA 类无法取得标准 EDIT 的 TextPattern。改用 CUIAutomation8 后在调试和 Release 构建复测。 |
| `selection-20261214T120714.0215098Z` | 首次无选区保护判定正确阻止传输，但测试面板仍继承了隐藏启动状态，无法通过焦点归还条件。显式显示并验证测试面板后通过。 |
| `selection-20261214T121816.7510168Z` | Release 27 项通过。含协议鉴权、真实标准 EDIT 读取、空值、密码、上限、超限、失效、挂起、并发容量，以及 8 项标准控件和 4 项 WinForms 控件的主动获取计数测试。 |
| `context/20261214T121615.8256466Z` | 独立浏览器集成夹具，Chrome 158 默认辅助功能，无预热。中英文及双屏四组选择与焦点恢复通过。此项证据位于 `target/context/`。 |

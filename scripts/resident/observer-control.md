# F-06 隐藏原生控件对照

用独立的 PowerShell 观察进程读取另一个受控进程的 Win32 编辑框，比较观察端和控件端各自的句柄趋势。该诊断不加载 Lexift、GPUI 或 AccessKit。结果只说明本对照中的行为，F-06 仍需单独检查实际应用的内存、句柄、线程和图形资源。

## 运行

在 Windows 和 PowerShell 7.4 以上版本使用 [独立入口](observer-control.ps1) 及同目录的 [原生辅助代码](ObserverControl.cs)。不指定 `-Run` 时只做离线检查，不启动进程或创建窗口。正式诊断输出每行一个 JSON 对象。每轮用新文件名保留首败。

```powershell
pwsh -NoProfile -File scripts/resident/observer-control.ps1 -Check
$stamp = [guid]::NewGuid().ToString('N')
pwsh -NoProfile -File scripts/resident/observer-control.ps1 -Run -Rounds 400 -Apartment MTA > "target/observer-$stamp.jsonl"
```

默认顺序依次运行下表各组。也可传 `-Mode FindSelf` 单测。需要对照线程单元或回收时，单独用 `-Apartment STA` 或 `-CollectObserver` 复跑。默认每组预热 12 轮，测量 400 轮，每 50 轮采样。参数为 `-Warmup`、`-Rounds`、`-Batch`。销毁全部窗口后和释放控件进程对象后各静置 1,200 毫秒，可传 `-SettleMs 12000`。

| 模式 | 每轮创建和销毁 | 观察进程的操作 |
| --- | --- | --- |
| NoUia | 是 | 不主动加载或调用 UIAutomationClient |
| Loaded | 是 | 只加载 UIAutomationClient 和 UIAutomationTypes |
| FromHandle | 是 | 从编辑框 HWND 取元素，检查进程、原生句柄和控件类型 |
| FindSelf | 是 | 从编辑框 HWND 取元素，按 Edit 类型执行 `FindFirst(TreeScope.Element)` |
| ReuseSelf | 否 | 同 FindSelf，预热和测量复用同一对 HWND |
| FindChild | 是 | 从父窗 HWND 取元素，只在自己的子树按 Edit 类型执行 `FindFirst(TreeScope.Descendants)` |
| ReuseChild | 否 | 同 FindChild，预热和测量复用同一对 HWND |

每组独立创建观察进程和控件进程。后者仅创建一个隐藏的 STATIC 父窗口和一个隐藏的只读 EDIT 子控件。两个窗口都没有可见位，不调用显示、激活、输入或取屏接口。每次租用都核对进程存活、不同 PID、线程、窗口类、父子关系、身份标记和代次。使用后再查一次，销毁后确认旧句柄已经失效。查不到隐藏子控件时只报告该组失败，不改可见性，不在桌面上另找元素。组间继续，任一组失败则入口返回非零。

默认 `-ExpectedControl Edit` 要求 UIA 角色为 Edit。此机的隐藏原生 EDIT 在 UIA 中报告 Pane，使用 `-ExpectedControl Pane` 另开对照。每次都检查固定的窗口类、HWND、进程、线程、代次、隐藏状态和指定 UIA 角色。FindSelf、FindChild 及相应复用场景以同一指定角色查找。两类输出不能混用，无法访问隐藏子树时保留失败。

## 读数

PowerShell 可能预加载 UIAutomationClient。`client_preloaded` 和 `client_loaded` 分别记录本轮首次显式加载前与采样时的实际情况。`queries` 是累计读取控件次数，含预热。`NoUia` 与 `Loaded` 必须始终为零。如果两组都预加载了组件，不据此比较加载开销。其余组每次都必须向本次拥有的窗口发起一次读取。

- `observer` 和 `source` 分别是两个进程用自身进程句柄取得的内核句柄、GDI、USER、私有内存、工作集、托管内存与二代回收次数。输出不保存窗口内容、PID、HWND、路径或异常正文。
- `initial` 位于预热前，`baseline` 位于预热后。测量期逐批记录 `retired` 或 `held`。末尾记录全部窗口已销毁、静置、控件进程退出、管道与进程对象释放后的观察端读数。进程退出后的 `source` 为 null。强制回收组另记 `collected` 和 `final-gc`。
- `summary` 中的 `delta` 是末批相对预热后基线的句柄数差值。`handles_per_round` 是基线及全部测量批次句柄数对轮次的最小二乘斜率。回收后、退出和静置阶段不参与拟合。状态 `measured` 只表明该对照的身份和生命周期检查完成。
- 优先在同一线程单元、同一回收设置下比较 NoUia、Loaded、FromHandle、FindSelf 与 ReuseSelf。再核对 FindChild 和 ReuseChild。若观察端只在更换窗口时呈近似每轮四个句柄的增长，应继续查看控件端趋势与退出后是否回落。若没有复现，也不能据此排除特定 UIA 提供程序或 Lexift 自身的影响。

# Windows 后台集成验证

在仓库根目录执行。需要 x64 PowerShell 7.4 或更新版本、Python 3 和可独占的双屏交互桌面。先确认测试键 Alt+Space 和 Alt+F8 当前无人使用。脚本在开始前再用 RegisterHotKey 探测。它仅向启动的程序或受控来源窗口发送输入。

```powershell
cargo build --release --locked --features native-tests -p lexift-next --bin lexift-next
pwsh -NoProfile -File scripts/background/run.ps1 -Binary target/release/lexift-next.exe
pwsh -NoProfile -File scripts/background/run.ps1 -Binary target/release/lexift-next.exe -Case rapid -Rounds 50
```

默认运行核心场景。另用 `-Case held -Rounds 100` 持有设置窗口的真实 UIA 元素，反复开关面板，确认原元素一直可访问。关闭所有窗口后再独立唤出 25 轮，检查 UIA 连接重新建立。也可传 `-Case normal`、`recovery`、`tray`、`config`、`host` 或 `rapid` 分别检查正常流程、双入口失败、托盘不可用、未来配置保护、消息宿主启动故障与连续跨字段保存。原生 UIA、受控键鼠、独立 SQLite 解码及截图结果位于 `target/background/` 的时间戳目录。失败时会保存当前进程未被遮挡的窗口图。配置在 `target/m3/profiles/`，每次随机生成不同名称，方便从 `profiles.jsonl` 回溯。

程序必须带 `native-tests`，正式程序不接受测试标志。快捷键冲突使用真实系统注册。托盘不可用由专用开关注入，用户按重试后恢复真实 Shell 登记。脚本不会重启资源管理器。提示窗口检测在 125% 及 100% 的桌面进行，截图只记录测试程序客户区，背景使用受控色块。操作结束或失败时释放热键和夹具。

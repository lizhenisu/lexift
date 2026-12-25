# VS Code 编辑器和集成终端的被动读取

Windows 11 x64 双屏测试。使用 PowerShell 7.4 以上、真实安装的 Microsoft Visual Studio Code、受控 Release 宿主。先运行 [check.ps1](check.ps1) 的离线测试，之后在独占、解锁的测试桌面单独操作。启动前检查没有其他 Code 进程，核对签名、程序摘要以及非便携模式。拒绝复用已有进程或配置。

```powershell
pwsh -NoProfile -File scripts/context/check.ps1
pwsh -NoProfile -File scripts/context/run.ps1 -NativeSelection Code -Binary $exe -Sha256 $hostHash -CodeSha256 $editorHash
pwsh -NoProfile -File scripts/context/run.ps1 -NativeSelection Terminal -Binary $exe -Sha256 $hostHash -CodeSha256 $editorHash
```

- 编辑器测试只打开当轮创建的纯文本文件。终端测试启动[空窗口](https://code.visualstudio.com/docs/editing/workspaces/workspace-trust)，使用新建的空白标签和空目录，不提供文件或工作区，不修改信任策略。若要求信任或许可，保留失败并退出。VS Code 的[用户数据和扩展目录](https://code.visualstudio.com/docs/configure/command-line)都在 `target/context` 的独立目录内。禁用扩展、[遥测](https://code.visualstudio.com/docs/configure/telemetry)、恢复旧窗口和父目录 Git 发现。常规模式沿用 VS Code 默认辅助功能设置，不在首次读取前查询编辑器的 UIA 文本。
- [专用终端配置](https://code.visualstudio.com/docs/terminal/profiles)使用[固定文本程序](terminal-source.ps1)，不开交互命令行。离线测试用同一组参数启动子进程，重定向标准流并核对输出、就绪和退出事件。明确关闭[选中复制](https://code.visualstudio.com/docs/terminal/basics)和会话持久化。测试只发送选择、面板唤出、预览、返回和确认按键，不调用复制或粘贴。
- 每次发送编辑器按键前验证受控进程、前台、唯一标题、屏幕、测试文档和配置。编辑器以 Ctrl+A 选择。临时按键 F7 创建独立终端，F9 调用其[全选命令](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/contrib/terminal/common/terminal.ts)。Lexift 面板在另一屏打开，Tab 预览的字符数和完整内容必须都符合预期，Esc 关闭后恢复原前台，退出时核对命令历史。
- 返回来源后用 F8 检查 VS Code 自身确认的[编辑器选区](https://code.visualstudio.com/api/references/when-clause-contexts)或[已聚焦终端的选区](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/contrib/terminal/common/terminalContextKey.ts)。只有对应条件成立才会新建空白、未保存的标签页，并通过同一窗口的专用标题确认。这个信号只证明存在选区，不能替代对完整内容的检查。终端使用[指定名称的配置](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/contrib/terminal/browser/terminalActions.ts)与一次性事件，不复用已有 shell。
- `-InspectEditor` 为单独的 UIA 诊断模式，可在应用读取前记录编辑器提供的范围类别。只保留数量及匹配类别，不保留任何 UIA 文本。`-EditorScreenReader` 仅在隔离目录将 [VS Code 屏幕阅读器支持](https://code.visualstudio.com/docs/configure/accessibility/accessibility)设为开启。两项均须单独标记，不能作为默认设置通过的依据。
- 保留 `target/context/<UTC>` 下的首败、结果、隔离配置和摘要。只检查测试会话。本组不覆盖多段物理范围、不同权限、系统剪贴板实际读写或其他终端。

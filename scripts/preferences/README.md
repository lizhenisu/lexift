# 设置中心 Windows 验证

使用 64 位 PowerShell 7.4 或更新版本、Python 3、独占可交互桌面和 100%／125% 两台显示器。脚本以真实输入驱动窗口，所有套件串行运行。保留用户原有语言、系统主题、缩放与登录选项。Alt+Space 和 Alt+F8 被其他应用占用时应退出测试。测试副本放在名称含中文与空格的唯一路径，运行前复核 SHA256。仅允许编译了 `native-tests` 的专用副本通过隔离身份和 PID 握手。

```powershell
New-Item -Force -ItemType Directory -Path target/m4 | Out-Null
cargo build -p lexift-next --bin lexift-next --locked --release --features native-tests
Copy-Item -LiteralPath target/release/lexift-next.exe -Destination target/m4/lexift-next-native.exe
foreach ($case in 'gallery','startup','resources','drafts','privacy','panel') {
    pwsh -NoProfile -File "scripts/preferences/$case.ps1"
    if ($LASTEXITCODE) { throw "failed $case" }
}
```

- [页面矩阵](gallery.ps1) 核查导航唯一选中、控件 bounds、可访问名称、背景和系统 DPI。完整矩阵 112 张，`-Smoke` 只做初筛。用 `pwsh -NoProfile -File scripts/preferences/review.ps1 -Run <本轮目录名>` 生成四张联系表，结合原图目视检查。
- [登录启动](startup.ps1) 使用 [独立且可清理的注册表路径](startup-fixture.ps1)，测试中文空格路径、初始读取不可用、重试、写入失败、重启、显式后台启动及键鼠开关。不会注销系统。安装器和真正登录时的启动还需另验。
- [关于和资源](resources.ps1) 对照 Cargo、EXE 和 UIA 版本。验证三个固定目标、模拟浏览器失败与重试。不会启动外部浏览器或发送反馈。
- [键盘与草稿](drafts.ps1) 走 Home、End、上下、双向 Tab、Enter 和空格，切换语言，取消录制、关闭及退出，再验证明确放弃。另用 [后台恢复测试](../background/run.ps1) 核对双入口失效时的退出确认。
- [清空与重置](privacy.ps1) 检查两类确认、取消、抢占默认热键、配置文件共享锁、独立 SQLite 写事务、重试、延迟恢复时禁止编辑、落盘和重启。只有本次专用目录内的配置和数据可参与。
- [面板偏好](panel.md) 检查临时值、键盘、数值边界、失败保留和重试、保存、隐藏、重启与实际最近命令标记。
- [托盘](../tray/README.md)、[外观与输入法](../appearance/README.md) 分开执行。正式发行构建不启用 `native-tests`。

证据位于 `target/preferences/<UTC 时间>/`。保留失败记录和原始图像，重新运行生成独立目录。收集程序异常时仅记录退出码、Rust 文件名位置和是否检测到借用异常。UIA 状态和截图只取本次测试副本。无障碍信息和结果截图用于互相校验。测试完成后复查有无剩余进程、热键及本轮登记项。

## 界面与内容语言

界面长期仅提供简体中文和英语。[双语检查](bilingual.ps1)要求 96 和 120 DPI，使用同一独立配置。先将翻译目标设为繁体中文、OCR 设为韩语，并保留快捷键草稿。在浅色下用鼠标、深色下用 Tab、Enter 和空格切换，检查两种缩放下等宽点击范围、仅当前语言出现的勾选标志、设置窗口身份、可访问名称、翻译配置摘要和识别偏好。每次切换后用底部按钮或 Ctrl K 打开快捷面板，检查位置、语言和输入焦点，按 Esc 回到原窗口。重启时验证持久化。只改测试配置，不发送翻译或模型请求。

```powershell
$fixture = 'target/m4/lexift-next-native.exe'
$sha = (Get-FileHash -LiteralPath $fixture).Hash
pwsh -NoProfile -File scripts/preferences/bilingual.ps1 -Binary $fixture -Sha256 $sha -Check
pwsh -NoProfile -File scripts/preferences/bilingual.ps1 -Binary $fixture -Sha256 $sha
```

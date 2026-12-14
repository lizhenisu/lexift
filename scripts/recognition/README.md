# 框选翻译原生链路

先运行 [本地识别与冻结底图验证](../ocr/README.md) 生成两套已校验的压缩包和 `target/platform-check/release/examples/freeze.exe`。本脚本只在明确的隔离身份下操作自己的窗口。请勿与其它操作键鼠、全屏或窗口顺序的验证同时运行。

```powershell
cargo build -p lexift-next --bin lexift-next --locked --features native-tests --release
$packages = 'target/m9/ocr/<校验批次>/packages'
$binary = 'target/release/lexift-next.exe'
pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -Check
pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -FirstUse -Language zh -Cycles 8
pwsh -NoProfile -File scripts/recognition/run.ps1 -Binary $binary -Archives $packages -Idle -Language en -Cycles 130
```

`-SetupOnly` 仅测缺包、停用和热键。使用已验证的合成源激活窗口，拒绝授予抓屏权限。完整测试重启进程后才以进程和窗口身份授权读取两块自建、完全不透明的色卡。100% 与 125% 屏幕应水平相邻。翻译目标为本机受控回环端点。复制写入隔离目录的摘要，不读写用户剪贴板。输出在 `target/m9/recognition/<UTC>`。框选计时从按键起算，直到两个窗口在预期屏上可见。拖动至显示计时包括脚本的按住、移动和等待，不表示模型本身耗时。测试阶段的失败和复测见 [M9 记录](../../.agents/work/m9-results.md)。

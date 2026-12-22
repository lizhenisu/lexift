# 划词工具条与前台输入

运行 [traffic.ps1](traffic.ps1) 时指定本项目 `target` 内通过 `recording-images` 构建的验证宿主、对应的 SHA256 和实际显示器 DPI。两档显示器分别运行。添加 `-Check` 只加载夹具和校验摘要，不启动桌面操作。

~~~powershell
$program = 'target/release/lexift-next.exe'
$hash = (Get-FileHash -LiteralPath $program -Algorithm SHA256).Hash
pwsh -NoProfile -File scripts/selection/traffic.ps1 -Binary $program -Sha256 $hash -Dpi 96
~~~

使用独立的测试配置和自有编辑框。真实点击分禁用、开启、首次打开标注、再次开启四段，各 160 次。Alt+A 必须初始空闲，试验启动后才注册。编辑框拦截 Ctrl+C、Ctrl+X、Ctrl+Z 并计数，不执行默认复制、剪切和撤销。每次切换核对工作线程数和焦点。前台场景串行，不能与其他输入、性能测量或设备切换并行。

证据置于 `target/preferences/` 的独立目录，记录到达时序、手势、输入、线程与关闭状态。独立的[系统结果](../../.agents/work/system-results.md)列出实测条件。

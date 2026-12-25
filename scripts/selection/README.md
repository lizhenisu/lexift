# 划词工具条与前台输入

运行 [traffic.ps1](traffic.ps1) 时指定本项目 `target` 内通过 `recording-images` 构建的验证宿主、对应的 SHA256 和实际显示器 DPI。两档显示器分别运行。添加 `-Check` 只加载夹具和校验摘要，不启动桌面操作。

~~~powershell
$program = 'target/release/lexift-next.exe'
$hash = (Get-FileHash -LiteralPath $program -Algorithm SHA256).Hash
pwsh -NoProfile -File scripts/selection/traffic.ps1 -Binary $program -Sha256 $hash -Dpi 96
~~~

使用独立的测试配置和自有编辑框。真实点击分禁用、开启、首次打开标注、再次开启四段，各 160 次。Alt+A 必须初始空闲，试验启动后才注册。编辑框拦截 Ctrl+C、Ctrl+X、Ctrl+Z 并计数，不执行默认复制、剪切和撤销。每次切换核对工作线程数和焦点。前台场景串行，不能与其他输入、性能测量或设备切换并行。

证据置于 `target/preferences/` 的独立目录，记录到达时序、手势、输入、线程与关闭状态。独立的[系统结果](../../.agents/work/system-results.md)列出实测条件。

## P-12 物理选区

在独占测试桌面单独运行。用 [build.ps1](build.ps1) 编译 Release 平台和驱动，先做判断函数的正反例。使用 [ranges.ps1](ranges.ps1) 的 `-Check` 验证原生夹具可以编译，不进行桌面操作。

~~~powershell
pwsh -NoProfile -File scripts/selection/build.ps1
if ($LASTEXITCODE) { throw 'selection fixture' }
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath target/m5/selection-release/selection-fixture.exe).Hash
pwsh -NoProfile -File scripts/selection/ranges.ps1 -Desktop -Sha256 $hash
~~~

仅使用新建的 Win32 EDIT 和 [Rich Edit 4.1](https://learn.microsoft.com/windows/win32/controls/about-rich-edit-controls)。96、120 DPI 各测单行、三行、反向、只读、空选区及密码。每轮限定进程、前台、线程、带一次性标识的标题、控件类、焦点和 DPI。通过[原生选区接口](https://learn.microsoft.com/windows/win32/controls/em-setsel)设置起止位置，独立用 [EM_POSFROMCHAR](https://learn.microsoft.com/windows/win32/controls/em-posfromchar) 取得每行首尾字符位置。核对实际被动读取的文字、换行风格、物理矩形覆盖和选区两端的排除点。防止混用换行、前后截断或把整个编辑框当作选区。拒绝读出密码和空白插入点，确认没有输入、复制指令或焦点变化。

证据在 `target/m5/ranges-<UTC 时间>`。只记录程序与夹具摘要、用例、换行类型、矩形数量、阶段和耗时。三个物理行属于一段连续选区，不代表三段彼此分离的选区。此项不测试剪贴板、权限隔离、外部应用指令或其他编辑器。

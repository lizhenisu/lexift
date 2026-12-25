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

## 两处不相邻的文字

先按上文构建驱动。另在 Visual Studio 的 x64 开发者 PowerShell 中编译[本进程 Rich Edit 控制器](Ranges.cpp)。只加载独立测试目录中与构建摘要相同、已锁定且不经过重解析点的控制器。正式应用和后台选区读取程序均不加载此文件。

~~~powershell
$receipt = pwsh -NoProfile -File scripts/selection/build-ranges.ps1 | Select-Object -Last 1 | ConvertFrom-Json
pwsh -NoProfile -File scripts/selection/ranges.ps1 -Desktop -Sha256 $hash -ControllerSha256 $receipt.controller
~~~

在独立的 Rich Edit 中开启多选，通过系统 [Text Object Model](https://learn.microsoft.com/windows/win32/api/tom/nf-tom-itextrange2-addsubrange) 设置第二段。只在窗口所属进程的同一线程调用。读取前后均核对两个子范围和实际字形位置。生产路径先读，随后驱动从同一已验证控件直接查询 [UI Automation 声明的选择能力](https://learn.microsoft.com/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextpattern-get_supportedtextselection) 和 [实际范围数](https://learn.microsoft.com/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextpattern-getselection)，不再请求文本。

只有两段按顺序返回、正文仅以换行分隔、首尾字形被覆盖且中间整行和两侧间隙均被排除，才计通过。若系统仅给出其中一段，保留能力值、实际计数和内容匹配类别。继续核对另一屏，最后整体返回失败，不写完成收据。不在其他应用中发送编辑消息，不读取完整文档或以模拟复制补全内容。

## 受控 WPF 复合控件

~~~powershell
pwsh -NoProfile -STA -File scripts/selection/ranges.ps1 -Check -Composite
pwsh -NoProfile -STA -File scripts/selection/ranges.ps1 -Desktop -Sha256 $hash -Composite
~~~

[单独的测试窗口](Disjoint.cs)使用三个实际 WPF 输入框，在第一和第三个输入框设置独立选区。复合控件的[选择接口](https://learn.microsoft.com/dotnet/api/system.windows.automation.provider.itextprovider.getselection)收集两个非空的系统范围，保持原始范围对象，不传入预先计算的文字或矩形。禁止读取整个文档或可见行。应用在独立进程内经系统 UIA 通道读取，另以 [WPF 的实际字形位置](https://learn.microsoft.com/dotnet/api/system.windows.controls.textbox.getrectfromcharacterindex)核对两个范围的首尾和五处排除点。检查控件焦点、进程、唯一标题、物理 DPI、编辑器选区与关闭后窗口释放。

这是使用实际 Windows 控件和自定义多选提供程序的协议测试。它与上文系统 Rich Edit 的原始提供程序分别运行和记录，不能作为其他应用多选能力的证明。

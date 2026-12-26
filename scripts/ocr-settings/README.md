# OCR 设置与结果窗回归

两套 PowerShell 7.4 脚本在仓库根目录启动，交互用例独占 Windows 测试桌面。只接受本仓库 target 下的 native-tests 构建。脚本创建新的隔离配置，先核对快捷键和进程 PID，在自有窗口中操作，最后关闭窗口并从合成空上下文的面板退出。不要与其他桌面自动化并行运行。单组可追加 `-Languages zh -Dpi 96`。结果窗可再追加 `-Cases ready` 等选项。

~~~powershell
cargo test --locked -p lexift-ocr-settings -p lexift-ocr-ui
cargo build --locked --release -p lexift-next --bin lexift-next --features native-tests
$packages = 'target/m9/ocr/<本次校验标识>/packages'
pwsh -NoProfile -File scripts/ocr-settings/run.ps1 -Check -Archives $packages
pwsh -NoProfile -File scripts/ocr-settings/result.ps1 -Check
pwsh -NoProfile -File scripts/ocr-settings/run.ps1 -Binary target/release/lexift-next.exe -Archives $packages
pwsh -NoProfile -File scripts/ocr-settings/result.ps1 -Binary target/release/lexift-next.exe
~~~

## 资源与语言设置

调用 `--test-profile`、`--ocr-settings` 及 `--test-ocr-archives`。安装源限定为 target/m9 下已验证的基础和韩文两个压缩包。脚本按内置清单复查大小和 SHA256，持有只读句柄直至退出。`-Check` 到此为止。交互测试只访问每轮新建、身份已核对的专属测试资源目录。测试专用的文件输入在传输首个事件处增加 1.2 秒可取消等待，便于复现切页及取消，不影响真实网络下载。

- 打开和调整语言不安装资源。自动、跟随界面和手动韩语保持相互独立。默认回车不批准安装。
- 取消下载、切换设置页、关闭正在下载的窗口分别验证临时目录回收和任务存续。
- 每次完整安装用独立 SHA256 逐一校验 11 项文件。停用、正常退出和重新启动后检查偏好及文件保留。
- 仅在隔离目录中检查新安装字典的无链接身份、大小和哈希，保持独占句柄不变再改动一个字节。刷新须显示损坏，修复后复查全部字节。
- Esc 取消移除，单独移除韩文时基础包保留。重新安装扩展再移除基础包，两者都应回收。

证据在 `target/m9/ocr-settings/<UTC>/`。本套件只验证受控档案安装和 UI 行为，不能证明生产下载地址可用、兼容每台机器的运行库环境，或已经覆盖推理引擎的资源占用。

## OCR 结果窗

调用 `--test-ocr-result ready|long|failed|busy` 启动合成窗口。默认对简中、英文和 96 / 120 DPI 的组合各跑一轮。检查初次展示不抢焦点、首次单击激活、键盘与鼠标选区、Tab 到复制全文、标题拖动和调整大小、长文末尾、空结果重试、忙碌取消、翻译仅在明确操作后进入以及关窗后仍可从后台退出。复制结果仅比较内存生成的预期 SHA256 与测试配置的摘要文件，测试进程不访问真实剪贴板。每次复制必须产生新文件标识，读句柄必须对应它，字节数和内容均与期望匹配，当前界面语言的反馈可见。另用[真实模型的贴图用例](../picture-ui/README.md)检查中英文跨行选择和关闭贴图后的结果窗口。翻译使用隔离的无凭证实例，不发送文字到远程服务。

证据在 `target/m9/ocr-result/<UTC>/`。结果窗夹具直接传入受控文字。识别正确率、截图与贴图输入的一致性须另用实际图像验收。

## 开发期检查

- `target/m9/settings-tests4.log` 中 9 项偏好页、安装与退役测试通过，另有独立文件完整性负控。检查器能够拒绝修改过一个字节的隔离字典。
- `target/m9/ui-tests1.log` 复现最窄英文布局中的操作越界和长文本高度回调遗漏。紧凑布局缩短操作区，尺寸测量改在排版后读取。测试平台需显式模拟失去激活后才释放其保留的输入句柄，已补充 16 种对象退役组合。最新 `target/m9/ocr-suite2.log` 中偏好 9 项和结果窗 10 项均通过，含复制时效、空白选区、控制器释放和剪贴板绕行保护。`target/m9/ocr-lint2.log` 记录严格 Clippy 通过。

短文默认 572 × 216 DIP。按实际显示行数增加高度，最高 720 DIP。保留 24 DIP 的反馈位置。复制反馈出现和消失时，正文和操作行应保持不动。在固定的柔紫主题下，复制选区、拖动标题、右下角收窄和再次复制时，首行必须仍有可见的高亮背景。逐帧对比首行字间区域和同一行右侧空白，独立拒绝未显示选区的结果。结果与失败两种状态均通过鼠标右下角实际收窄到 362 × 208 DIP，核对图标与翻译范围、错误重试和手动大小保留。

## 全套结果窗口复核

先执行上面的 result.ps1 默认四种情形，再使用相同的受控程序和资源，只运行贴图单行和双行两种情形，语言顺序为英语、简体中文，DPI 顺序为 96、120。两批按顺序运行。需要带 Pillow 的独立 Python。两个时间戳分别来自对应命令的输出。

~~~powershell
& ./scripts/picture-ui/run.ps1 -Binary $appCopy -Languages en,zh -Dpi 96,120 -Cases ocrView,ocrLines -Archives $archives
python -I -B scripts/ocr-settings/test_result_review.py
& $python -I -B scripts/ocr-settings/result_review.py $resultStamp $appHash
& $python -I -B scripts/ocr-settings/result_review.py $pinStamp $appHash --pins
~~~

[独立复核](result_review.py)按场景顺序验证交互与复制记录、退出、尺寸和图片。面向两块工作区足以放下 572 × 720 DIP 的参考显示器，允许像素取整。逐张解码，核对可见明暗、实际主题、尺寸和重复帧。仍需人工查看图像，不能据此判断所有文字和布局。仅贴图使用真实模型。两组都不读取真实系统剪贴板、个人资料或用户模型。旧证据没有每次文件更新和当前语言的独立确认位，不能通过这个检查。

## Windows Release 实测

2026-12-15 本地时间，首轮设置四组通过，证据位于 `target/m9/ocr-settings/20261214T160758.5310015Z`。结果窗首轮出现两类问题，均保留首次现场。

- `target/m9/ocr-result/20261214T160922.5062182Z` 的 Shift 加方向键未产生预期选区。夹具改为按 Windows 扩展键发送，仍限定本轮拥有焦点的合成窗口。
- `target/m9/ocr-result/20261214T161024.8969073Z` 的长文初始高度停留在 380 DIP。隐藏阶段的预排版早于窗口可见，宿主错判用户已调整大小。现改为下一帧核对修订号与宽度，在原生窗口就绪后重新测量。长文恢复到 720 DIP，手动缩放仍保留。

复测使用 `target/m9/lexift-next-round4.exe`，SHA256 为 `1B8EF756AE3EB7565C8EDAF460FEECC8457D5B573E305B11B1534DD66A653814`。中英、明暗主题、100% 与 125% 两屏全部通过。资源设置四组在 `target/m9/ocr-settings/20261214T161643.4140803Z`，结果窗 16 组在 `target/m9/ocr-result/20261214T161601.2786485Z`。查看了安装成功、受损反馈、短文选区、失败重试与长文滚动到底部等原生渲染图。范围限本页列出的窗口和受控输入。

## 结果窗口的强调色和键盘焦点

在同一个专用 Release 程序上单独运行。交互阶段需要无其它输入的双屏桌面。例中的 `$binary` 指向本轮受控的 native-tests 映像，`$stamp` 来自输出的证据目录。Python 需要 Pillow。

~~~powershell
pwsh -NoProfile -File scripts/ocr-settings/result.ps1 -PaletteGrid -Check
python -I -B scripts/ocr-settings/test_palette_review.py
pwsh -NoProfile -File scripts/ocr-settings/result.ps1 -PaletteGrid -Binary $binary
python -I -B scripts/ocr-settings/palette_review.py $stamp (Get-FileHash -LiteralPath $binary).Hash
~~~

每种语言和 DPI 分别组合浅色、深色、跟随系统与六种强调色。72 个全新配置各采集四张客户区图。先用键盘选择第一行，再按 Tab 转到复制全文并核对七个控件的可访问名称。鼠标拖到最小尺寸，验证保留的选区可单独复制，反馈前后的布局不动，退出后临时快捷键已释放。全套复核要求顺序和数量完整。指定语言或 DPI 的子集只供诊断。

复核器独立读取像素，分别核对标题和正文、第一行选区及同行空白、复制主按钮、焦点变化和成功反馈。跟随系统使用当时的应用外观偏好，记录与相同显式模式像素完全一致的图数。不会更改系统主题。使用合成文字和隔离复制摘要，不能代替模型推理、系统剪贴板或多应用粘贴。窗口翻译、错误和长文仍由默认四组测试负责。

## 下载中退出

给 `run.ps1` 加上 `-QuitActive`，继续使用同一组本地归档参数。该场景在基础包仍位于暂存目录时从面板退出，检查进程、窗口、热键、暂存项和已安装包，然后用相同测试配置重启，确认空闲状态和再次退出。原有正常安装、取消、修复和关闭场景另外运行。见[实测记录](../../.agents/work/system-results.md)。

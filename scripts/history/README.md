# 历史独立回归

## 入口和安全边界

第三版验证收据单列设置写锁引起的诊断。写锁前无记录，故障注入后只允许正确轮转槽中的一条 `preferences` 计数行。故障计数为 1，跳过计数为 0。命令、用户路径、搜索词、额外行和非预期日志仍拒绝。SQLite 文件和侧车文件的原有数量、内容和一致性检查独立保留。

在仓库根目录运行。需要 PowerShell 7.4、支持 SQLite 3.37 以上的 Python 3 和 Windows 交互式桌面。本套件只接受 `target` 下启用 `native-tests` 的专用副本。启动参数包括 `--test-profile` 和以下一项。

| 参数 | 验证场景 |
| --- | --- |
| `--clipboard-history` | 无焦点文字窗口，首次同意、固定、拖动、八向缩放、操作反馈和关闭 |
| `--history-settings` | 记录上限、全角输入、暂停及重启、清空确认和锁竞争 |
| `--image-history` | 三类来源、键鼠选择、预览、PNG 输出、独立解码、删除与清空 |
| `--background` | 命令取消、失败与成功、WAL 留存、中断后重启、恢复次序及清空 |

```powershell
pwsh -NoProfile -File scripts/history/run.ps1 -Check
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -Cases images -Languages en -Dpi 120
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -GeometryOnly
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -ReopenOnly
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -ImageCapacityOnly
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -ImageCyclesOnly -Cycles 100 -MeasureSuspend -Languages en -Dpi 96
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -CorruptionOnly
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -CommandsOnly
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -CommandsOnly -SkewedClock
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -CommandsOnly -RapidCommands
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -CommandsOnly -RapidCommands -WriterLock -RetiredPreview
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -LongTextOnly
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -EditorOnly
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -EditorOnly -Editors changed -Languages zh -Dpi 120
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -EditorOnly -Editors toolbar
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -StorageOnly
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -StorageOnly -StorageCases retry -Languages en -Dpi 96
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -StorageOnly -StorageCases review-page -Languages zh -Dpi 120
pwsh -NoProfile -File scripts/history/run.ps1 -Binary target/m10/lexift-next-native.exe -FeedbackOnly
```

`-Check` 编译辅助代码，校验独立 PNG 和透明 RGB 负例、SQLite 表与 WAL 边界、合成数据的内存 DPAPI 往返。交互式测试需独占桌面。默认交叉两种语言、96/120 DPI 与两种窗口共八个独立配置，深浅模式交叉。启动前确认应用快捷键空闲，逐次核验副本哈希、唯一配置目录及标记文件身份。仅 `-EditorOnly` 使用受控选区进程，检查 Alt+1、Alt+A、Alt+S、Alt+T、Alt+X 注册和退出释放。其他组默认要求 Alt+A 一直空闲。如果外部程序已注册 Alt+A，可在不向编辑器发按键的独立组中使用 `-BusyAnnotation`。此时该快捷键从预检、运行到退出均应保持占用，不注册、不触发，拒绝与 `-EditorOnly` 同时使用。点击前检查 HWND 和进程，文字窗保留测试源前台。检查首次授权说明及暂停提示的真实无障碍名称和边界，普通窗、紧凑窗和设置中心分别记录。测试不会向系统发送粘贴键。Esc 作用域检查通过临时注册的可用性判断，关闭分支只投递自有窗口的合成 WM_HOTKEY 消息。

`-EditorOnly` 使用测试脚本自身线程创建的空白 Win32 控件，将 `--test-selection-source` 限定为该进程。实际执行前台、焦点、最近输入时间、修饰键和 Windows UIA 运行时身份检查。普通可编辑输入框须三次通过，独立验证完整多行内容的摘要。只读、密码和按钮须在第一次检查时拒绝。另两组在第一次身份确认后暂停，分别改变同一窗口内的焦点及关闭历史窗口，检查冲突操作禁用、没有写入和注入。测试路径使用内存传输，窗口输入框保持空白。`history-probe.bin` 只记检查数、通过数、内存写入数、模拟粘贴数及结果码。真实生产剪贴板和物理粘贴仍需单独验证。

单独选 `-EditorOnly -Editors toolbar` 时，第一个受控控件写入固定合成短句，只在此项开启划词工具条。从实际鼠标划词打开第三个按钮，检查工具条销毁、历史无焦点和未启用存储。固定后重复划词复用窗口及位置。解除固定后再次划词销毁旧窗口，从同一入口重开保留 12 条合成样本。关闭历史后不应恢复旧工具条。

`-StorageOnly` 逐场新建独立配置，启动与退出均走受控宿主。以下每组都需确认仅产生一个完整的历史文件，且没有样本文字明文。

| 参数 | 检查 |
| --- | --- |
| `consent` | 只读共享打开新建配置，启用时拒绝替换。开关、条数和存储不变，释放文件后重新同意并重启 |
| `preferences` | 分别占用历史设置文件后暂停、修改保留条数并重新启用，确认说明对应错误。解锁后原开关和应用按钮可重试，保留输入草稿，不显示存档重试。重启验证设置及记录 |
| `readonly` | 核对受控目录、路径及打开的文件身份后用句柄设置只读。验证删除失败原件未变，恢复属性后再确认删除 |
| `slow` | 测试版写线程停留 1800 ms，确认已接收 12 条且退出前文件尚不存在。通过面板退出，检查密文、重启条数和最后一条完整传输摘要 |
| `retry` | 已有 12 条时锁住文件，再接收第 13 条。退出提示用 Enter 或 Esc 返回设置，解锁、重试和重新打开均不得少一条 |
| `discard` | 同样的占用下，只有明确点击退出才允许放弃本轮未保存改动。重启核对旧密文和 12 条原记录 |
| `review-page` | 确认清空后暂缓受控请求，前往通用页再返回，旧确认失效。重新打开后仍有原记录，新确认可以清空 |
| `review-close` | 确认后关闭并检查原设置窗口句柄销毁，再放行请求，旧窗口没有清空权限 |
| `review-new` | 确认后先向隔离服务提供第 13 条合成样本，检查提示、重启后记录数及新增项全文摘要，明确再次确认后才清空 |

`-FeedbackOnly` 预先占用新建的空白复制回执文件，触发传输后的受控回执失败。点击提示与下方真实条目重合的区域，确认不穿透。释放占位句柄后再主动复制，核验全文摘要、单行反馈寿命、跨行删除确认及重启后的目标。不模拟物理剪贴板故障。

每个配置都在 `target/m3/profiles` 下新建，`context` 标记为空来源。普通文字测试只在明确启用后插入样本，暂停记录的长文测试在启动前预置自己的合成密文。真实 Windows 用户级 DPAPI 加密并原子写入临时配置目录，复制及粘贴核对内存替身的内容哈希和次数。图片复制检查同一直接输出成品的测试 PNG，历史保存进入[共享预览](../save-preview/README.md)，取消后选择与焦点不变。真实 PNG 仅写入新建测试配置下的 `output.png`。使用独立 Python 解码器核对 PNG 结构、尺寸、每个像素四通道，包括全透明处的 RGB。截图和检查记录仅留在 `target/m11/history/ui/<stamp>` 下，不提交样本。

`-Cases images` 在真实窗口检查普通横图、纵向长图和最窄窗口中的长图。结合 UIA 提供的预览区域、实际 DPI 和原图宽高比，计算四边留白。用已经采集的受控客户区像素核对内外各四条边，要求图片边缘完整、内容不进入操作条。共用目录的真实长图在[截图样式回归](../capture-style/README.md)复用同一个检查。`-Check` 同时检验完整图、溢出和底部缺失三个对照。

`-ReopenOnly` 在同一真实窗口拖动标题，改变选中项后通过命令面板重新进入，确认位置、窗口身份和选择未变。分别双击导入图、使用编辑按钮重开长图和按 Enter 重开截图。确认各自尺寸、画面以及干净的撤销重做栈。跨屏清空后检查独立贴图仍保留原始像素。

`-ImageCapacityOnly` 用三份共享的合成资产提交 23 个来源，检查只保留最近 20 项。窄窗口中按上下键遍历并在两端额外按键。逐项检查唯一选中、可见边界、来源名称和物理尺寸。删除新条目后通过命令面板重开，确认未恢复被删除项。

`-ImageCyclesOnly` 在同一隔离进程内反复打开图片历史和另存预览。每轮在双屏间交替，三类来源轮换。取消后检查选择、焦点和两处 HWND 均已销毁，未留下输出。打开、关闭和静置后分别记录进程私有内存、工作集、句柄、线程、GDI、USER、窗口及 GPU 性能计数器。只在计数器有效时比较 GPU 内存，隐藏窗口或缺失的采样不能计作已释放。

追加 `-MeasureSuspend` 时，等待进程自行卸载图形会话、归还空闲驻留页，并在两个隔离信号到达时分别采样。最后通过命令面板重新打开图片历史并检查三种来源仍在，可编辑、可另存及再次关闭。

`-CorruptionOnly` 单独检查损坏恢复。在全新隔离配置内生成已加密的 12 条合成内容，退出后比对路径、单链接文件身份与打开句柄摘要。英语 96/120 DPI 分别截断和翻转末位，中文 96/120 DPI 分别追加字节和破坏头部。重新打开设置，核对错误反馈、取消确认与重启保留损坏文件，确认清空后恢复空历史且原偏好不变。

`-CommandsOnly` 在全新配置内使用独立 SQLite 读取器。先取消受控查询，再执行一次成功命令，允许本次隔离数据库进入 WAL 模式。读取器持有第一份快照，下一次真实命令提交后保留未合并的 WAL。只对本次脚本启动且进程对象、路径、哈希、专用标记、窗口及焦点均匹配的宿主执行中断。先检查数据库、WAL 与共享内存索引里是否含有合成查询、路径或图片标识，再由程序自己启动恢复。复核表、索引、记录次序、时间、取消清空与确认清空，正常退出后仅有退出命令。`-RapidCommands` 在同一次系统双击间隔内操作同一行，验证仅提交一次。这里在写入提交后中断进程，未模拟整机掉电。

第四版记录从 `layout.jsonl` 独立核对单行搜索结果。保护设置文件时应显示保存失败，使用 `-WriterLock` 时再测操作已完成而历史记录未写入。发送 Enter 前读取搜索框和命令行的客户端坐标，等待通知动画稳定后记录正文及关闭按钮，再实际点击关闭。通知须独占列表和快捷键提示之间一行，按钮和正文互不重叠。三次测量的搜索焦点与操作位置保持不变，关闭后恢复原尺寸。`-SkewedClock` 只测顺序。前三版保留原检查，不回填新版的几何结果。

在该独立配置开始写入前，读取事务已固定第一份快照。停止进程后，按 [SQLite 写前日志格式](https://www.sqlite.org/fileformat2.html#walformat)复算日志头和每帧的累计校验值，核对字节序、页序号、代号、页内容和提交标记。只接受完整日志，并要求在数据页中找到预期命令。受控场景没有旧检查点留下的尾帧。普通 SQLite 恢复不使用此脚本，真实重启时仍由应用自身恢复。单独的 `test_command_wal.py` 在本项目 `target/m11/history/wal-controls` 中建立新的合成数据库，保留失败样本的检查结果。不会打开现有配置和数据库。

`-SkewedClock` 与 `-CommandsOnly` 单独组合。Python 在内存中按安装夹具的精确表定义生成两条时间戳相同、时间在次日的命令记录，用 SQLite 序列化接口将整库交给 PowerShell。只允许在本轮尚未启动的新配置中独占新建，随后只读核对。程序打开时先检查两项的命令 ID 排序，切换一次主题并重开面板，正常退出并重启后再核对。界面空查询中退出项保留在最后，数据库中的退出时间按实际排序。测试不会改变系统时钟。

`-WriterLock` 仅用于 `-CommandsOnly`。隔离配置中已有一笔成功记录后，通过独立进程取得 SQLite 写锁并持有至少 5.5 秒。切换主题应生效一次并及时说明记录未保存。确认清空时应报告失败并保留记录。释放写锁后继续测试正常记录、WAL 恢复和清空。两次切换分别以本配置目录的文件变更事件计数，最终文件只能发布一次。

`-RetiredPreview` 仅用于 `-CommandsOnly`。先等待受控后台工作线程计算好合成文本预览，关闭面板并重开空面板后才放行旧响应。检查重开窗口仍接受输入、未展示原文或错误、数据库摘要和记录数不变。放行机制只在带测试特性的宿主使用，五秒内无放行标记即失败。

`-LongTextOnly` 只在内存中生成 200 条合成样本，经 Windows 用户级 DPAPI 加密后写入新目录。保持记录暂停。第一条含多语和换行，UTF-8 长度恰为 1 MiB。检查窄窗口的可访问摘要、虚拟化行数、滚轮切换到首尾、传输替身收到的完整字节、未确认删除与重启后的密文摘要。

## 重算专项结果

命令复核按每次运行的原始顺序核对配置标识、语言、DPI 和所有事件。普通查询、写入竞争、迟到预览与双击分别有固定的事件序列。受控进程中断时必须同时检查数据库、WAL 和共享内存索引。拒绝缺失、额外、重复或错序事件，以及重复 JSON 字段、用布尔值替代计数、非整数毫秒或不符合声明的故障分支。只读取运行目录中的收据和配置标识，不打开实际配置目录。

`results.py` 只接受已知宿主的 SHA256 和 `target/m11/history/ui` 下的批次时间戳，核对真实执行的语言、DPI、配置数量、隔离标志和各项结果。范围包括文字偏好、损坏、长文、复制反馈、受控编辑器、划词、存储故障、命令提交与恢复、八向缩放、图片来源与选中、预览边界和重复窗口。图片预览要求第二版记录，并用实际窗口尺寸与 DPI 重新计算居中尺寸，旧版缺少边界读数的图片套件不能通过该项。生命周期检查从每轮原始进程样本重新计算资源差额，列出实际观测到的 GPU 样本数和休眠前后值。未给出的语言、场景或其他构建不会自动计为通过。脚本不读取配置、正文、图片或密文。

```powershell
python -I -B scripts/history/results.py --check
python -I -B scripts/history/test_command_results.py
python -I -B scripts/history/test_command_wal.py
python -I -B scripts/history/results.py CBA2EABC1A857BC3D8A022356F2C9254791FC93F03746897D31790561F2E887D 20261219T163205.9649744Z 20261219T164220.9007934Z
```

## 已有证据

- `target/m11/history/combined-tests3.log` 通过 15 项历史规则、10 项加密与隔离传输、10 项 GPUI 组件测试。首版最窄英文同意按钮与页脚相交，紧凑模式移除重复图标，点击和边界均有回归。另留 `combined-tests2.log` 记录早期透明色夹具误用了坐标边界，修正为 6 × 1 的负坐标矩形。
- `target/m11/history/all-lint3.log` 通过三个历史包全特性严格 Clippy。`clipboard-tests2.log` 通过 3 项隔离平台守卫检查。另有 `popup2.log` 和 `worker-tests1.log` 分别验证窗口几何与选区协议。
- `ui/20261214T173917.3599414Z` 在快捷键预检时停止。完整限定测试源类型并重查空闲后，`ui/20261214T174012.1754127Z` 遇到确认框进场时坐标变化，已改为动画结束后重新读取控件位置。
- `ui/20261214T174114.2434877Z` 的 round3 完成 8 组。每条图片输出均核对 137,280 像素，原始 RGBA SHA256 为 `eea88d29c18cbe29002896c74e1264dd774ef6259929f3030d3855e89e2b2b0e`。英文紧凑视图的长图标签有省略，已改短，完整名称保留在辅助功能树。
- `ui/20261214T175804.0219556Z` 的 round5b 首次八向缩放有一步未达目标。为每个方向记录实际增量，拖动终点停留 120 ms 后 `ui/20261214T175844.9162534Z` 完成 8 组，双语言固定保持与解除、真实外点、悬停 Esc 注册／注销和定向合成消息通过。已目检最窄英文不再省略。随后平台层增加直接使用鼠标松开消息坐标的处理，`-GeometryOnly` 脚本在最后移动后立即释放鼠标，专门验证该分支。
- `ui/20261216T074501.7699915Z` 的 `-GeometryOnly` 实测四组共 32 次立即松键全部通过。`ui/20261216T075015.9042841Z` 重新执行完整八组通过。
- `ui/20261216T075614.4319240Z` 的 `-ReopenOnly` 在两个 DPI 和两种语言检查三个来源的重新编辑、像素尺寸、历史选中身份与空撤销栈。共 12 次编辑器重开、4 次将历史移到另一块显示器后清空，已打开的 480 × 286 贴图实际颜色仍存在。详细版本见[专项记录](../../.agents/work/style-save-results.md)。

## 未覆盖环境

本套件只使用合成输入、隔离存储和内存传输。Windows 系统剪贴板通知、真实向其他应用写入和注入粘贴、生产版防截屏策略未在该隔离套件验证。图片历史重开使用受控种子，真实截图和长图写入历史、含标注对象的重开、截图 R 与冻结帧浏览见[截图样式](../capture-style/README.md)和[保存预览](../save-preview/README.md)。每次候选构建需重新校验，过往构建通过不代表候选已验收。

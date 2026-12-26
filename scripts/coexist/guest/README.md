# 正式旧包与 Lexift Next 双包验证

[文件检查点与合成预设](CHECKPOINTS.md)补充下面的 A、B、C 三条流程，并把另行授权的独立清理场景 D 单独记录。预检和文件检查点不执行安装、卸载、清理或快照操作。下文的专用控制台会实际操作安装和卸载，只能在满足全部隔离条件的来宾内启动。文件校验结果不能代替真实来宾交互和平台隔离证据。

A、B、C 的 Windows 11 实测批次及其构建范围见[部署记录](../../../.agents/work/deployment-results.md)。预检成功只证明输入文件符合已核对的版本与摘要，不能证明已经完成安装、共存、升级或卸载。原生隔离源码副本的证据见[上级说明](../README.md)，两组结果分开登记。

## 旧版来源和版本偏差

[GitHub 的 v0.0.1-rc.18 预发布页](https://github.com/lizhenisu/lexift/releases/tag/v0.0.1-rc.18)提供了已发布的安装器、便携版和校验文件。[资产清单](https://github.com/lizhenisu/lexift/releases/expanded_assets/v0.0.1-rc.18)与[公开校验文件](https://github.com/lizhenisu/lexift/releases/download/v0.0.1-rc.18/SHA256SUMS.txt)列出的两个包摘要一致。远端附注标签对象是 bd6cc05123ccfec7a5655e8cbd9ed8c6e1175b7e，解引用到[提交 93921ed](https://github.com/lizhenisu/lexift/commit/93921edddc2544df453bd962f0b83ef42eb09f45)。这些证据建立了发布记录与标签的对应关系，不能证明构建可逐字节复现。

| 对象 | SHA256 |
| --- | --- |
| Lexift-0.0.1-rc.18-windows-x86_64-setup.exe | 711a19d9f8770a9c4c83baebb428782572c052dd736467f03d50250eac169de9 |
| SHA256SUMS.txt | 4a124d6f4e24e52daae003d0acf4c5ec83a6c9ea7c0ffe330cb2757e7875d097 |
| 安装器中的 lexift.exe | d0cf2dc847f99f1648ac6f0f444460ed6c49fe22de8d345735d88fbdc6557b60 |
| Lexift-0.0.1-rc.18-windows-x86_64-portable.zip，仅核对清单 | 04611f26165e8b0e2b2daf4bcc9c54579b7e5d995e8789e52b2d0f9d3fe6061c |

**旧包的外壳版本与载荷版本不同。** [旧版 packager.toml](https://github.com/lizhenisu/lexift/blob/93921edddc2544df453bd962f0b83ef42eb09f45/packager.toml)仍为 0.0.1-rc.14。经固定 SHA256 的公开包，其 x86 NSIS 外壳的 FileVersion、ProductVersion 和安装脚本中的版本均为 rc.14，实际内含的 x64 lexift.exe 两项版本资源均为 rc.18。[旧安装脚本](https://github.com/lizhenisu/lexift/blob/93921edddc2544df453bd962f0b83ef42eb09f45/packaging/windows/installer.nsi)将安装器版本写入卸载登记。来宾实测时应记录 DisplayVersion 的真实读值，单列这个旧版元数据问题。**不能**仅凭 rc.14 版本号允许其他旧包，也不能认定同哈希的 rc.18 负载已经完成安装。

## 只读双包预检

在只读介质中保留旧包与同目录的 SHA256SUMS.txt。Next 使用构建流程输出的安装器、同名 .exe.json 与 .exe.sha256。由验证控制器单独传入可信构建记录中的 SHA256，禁止以现场重算值代替可信来源。可同时提供由打包流程生成的较早版本升级夹具，它只用于验证升级路径，须与 current 包区分。

Windows x64，Python 3.12+，无需第三方模块和管理员权限。在此脚本目录运行下列只读命令。包路径均由控制器传入完整本地路径，不使用网络路径、重解析点、重定向磁盘或旧开发工作树。仅核对两包时省略最后一对升级参数。

~~~powershell
$options = @(
    '--old', $oldPackage,
    '--next', $nextPackage, '--next-sha256', $nextTrustedSha256,
    '--previous', $previousPackage, '--previous-sha256', $previousTrustedSha256
)
python -I -B .\preflight.py @options
if ($LASTEXITCODE -ne 0) { throw 'Package identity mismatch' }
~~~

预检不启动任何应用或安装程序，不写文件、注册表或系统设置，不访问网络、用户配置、剪贴板或凭证。它校验输入与清单、两种 NSIS 固实压缩流的 CRC、包内产品 ID 和卸载键，在内存中验证 PE 资源树、架构、版本、原文件名及 asInvoker、uiAccess=false。Next 还核对部署程序、许可证和依赖声明的 SHA256。检查器只识别当前已经审查的包布局，构建格式或签名封装变化时先独立复核。

历史记录仅允许两份确切的 [M7 归档组合](../../../.agents/work/m7-results.md)。它们的部署助手没有 PE 版本或清单资源，单独要求安装包、主程序和部署助手摘要全部匹配，检查助手架构、子系统与资源目录确实为空，标记版本缺失。新包使用内嵌版本验证，不能沿用此例外。可用 `--next-record-sha256` 和 `--previous-record-sha256` 绑定独立保存的构建记录摘要，升级对照要同时提供两者。

预检输出的 guest_isolation_checked、installation_tested 与 signature_trust_tested 始终为 false。这个检查不提供代码签名或发布者信任结论。不要因验证目的禁用 SmartScreen、防病毒、证书或执行策略。身份不符、包不完整、权限提升、策略阻断时停止，不执行来宾流程。

### 从实际 M7 试用包升级

常规调用继续要求带有 `previous` 构建标记的前序安装器。另用 I 场景独立测试实际已交付的 M7 试用版。只在目标版本严格更新后，在原有预检参数中加入 `--from-m7` 和两份受信的记录摘要。前序文件必须是已存档的 `0.1.0-alpha.1`，保留原始 `current` 角色和文件，逐项核对[安装器、程序、部署助手、构建记录与校验文件](preflight.py)。版本相同、不同构建、旧辅助包、缺少摘要或目标缺少新清单时拒绝。

将 [I 入口](upgrade.ps1)与安装验证脚本装入仅含 I 的光盘。专机控制台在来宾内以同样参数复算光盘上的预检文件并匹配受信摘要。只在一次性空白来宾账户按 [I 的原生流程](../../installation/sequence.ps1)运行，向 `run.ps1` 显式传入 `-PreviousVersion 0.1.0-alpha.1`。核对 `session.json` 中的 `previous` 和 `old_app` 与预检中的试用安装器和程序一致，且预检未占用、实际执行了安装。成功回执包含 `from_m7=true`、`previous` 和 `previous_app` 两个小写摘要，用 `--case I --from-m7` 独立重算。与常规 I、C 的结果分别留档，禁止跨批次拼接或把预检通过认作已安装。

## 来宾准入和回滚

以下步骤只由拥有专用隔离环境的验证控制器执行。宿主机不运行旧正式程序、安装器、卸载器或安装脚本。没有可信来宾时把矩阵保留为环境未覆盖。

1. 由虚拟化平台确认可还原的离线 Windows 11 x64 专用快照，空白普通本地用户、无管理员权限、无真实数据、无凭证和云同步。记录匿名快照编号与 OS build。使用独立来宾控制台。确认网络断开、剪贴板双向共享与历史同步关闭、共享文件夹、增强会话、驱动器重定向、拖放、宿主账户整合均关闭。不在宿主上变更安全策略或现有账户。
2. 输入经只读本地介质提供。只携带预检脚本、包、校验清单与可信摘要。采用[文件检查点](CHECKPOINTS.md)时另带对应的只读检查脚本、包证明和六个固定合成样本。再次在来宾内执行只读预检。不得使用映射回宿主的开发目录。若虚拟机身份、共享开关、普通账户或回滚点不能由平台确认，停止。仅有系统版本号或“启用了虚拟化”不能证明隔离。
3. 确认来宾无两个产品的进程、快捷方式、安装目录、数据目录、卸载项、登录启动项及旧版产品项。检查下表所列固定位置的存在性，不读凭证或设置信息。若原始快照不干净，换用可信空白快照，不手动清理已有安装。旧安装器的静默模式可能按名称结束 lexift.exe，必须在每次旧包安装或卸载前核实已无同名进程。
4. 在每个场景前从同一空白快照开始，重新核验隔离条件、输入摘要及目录空白状态。安装只改变来宾中本轮临时用户的应用状态。发生错误先保留脱敏的检查点与首次失败结果，不点击“继续”、不强杀其他进程、不人工删除注册项。所有场景都以关闭来宾并还原快照收尾。仅导出无路径、无正文、无密钥的检查结果，禁止挂载来宾用户目录到真实账户。

## 来宾内的身份断言

使用 HKCU 64 位视图，卸载项位于 Software\Microsoft\Windows\CurrentVersion\Uninstall，启动项位于 Software\Microsoft\Windows\CurrentVersion\Run。仅检查本轮已证明所有权的文件和两个产品的固定项。卸载目标必须等于已验证安装目录内的对应文件，拒绝外部路径、链接、未知参数或未经确认的同名进程。不得直接执行注册表里存储的任意命令行。

| 项目 | 旧版 | Next |
| --- | --- | --- |
| 标识 | com.lexift.app，核对 NSIS 与快捷方式 AppUserModelID | com.lexift.next，核对 NSIS 与卸载项 InstallId |
| 默认安装位置 | %LOCALAPPDATA%\Lexift\lexift.exe | %LOCALAPPDATA%\Programs\Lexift Next\lexift-next.exe |
| 卸载项和卸载文件 | Lexift，uninstall.exe | LexiftNext，Uninstall.exe |
| 产品登记 | Software\Lexift\Lexift | 卸载项的 InstallId、InstallLocation、DisplayVersion、登记的文件摘要 |
| 登录启动值 | Lexift | LexiftNext |
| 数据位置 | %APPDATA%\Lexift\config.toml，%LOCALAPPDATA%\Lexift 的应用数据 | %LOCALAPPDATA%\LexiftNext\config.toml、recent.sqlite3 |
| 进程互斥体 | Local\Lexift.SingleInstance.0.1 | Local\LexiftNext.Desktop |
| 快捷方式名称 | Lexift.lnk | Lexift Next.lnk |

旧版程序目录与其部分数据可能共用 %LOCALAPPDATA%\Lexift，默认卸载后目录仍存在不一定表示失败。检查应用文件与保留数据各自的状态。Next 使用独立目录，校验安装的二进制摘要与预检结果一致，且卸载程序、菜单与桌面快捷方式和许可文件摘要对应登记值。旧版有独立的卸载项和快捷方式 AppUserModelID，不要求它具备 Next 的 InstallId 字段。

## 来宾回归矩阵

每次运行先核对相应安装器或卸载器的文件身份和摘要。安装、卸载均用当前用户模式。旧包与 Next 的静默安装选项为 /S，旧包不传 /R，不自动启动。Next 可用 /DESKTOP 创建额外快捷方式。普通卸载保持默认保留数据，等待卸载器及其临时副本结束、登记和磁盘状态稳定后再判定。不依赖单一退出码。禁止添加 /DELETEUSERDATA，禁止将任何系统目录或其他产品目录作为安装路径。

| 场景 | 顺序 | 通过条件 |
| --- | --- | --- |
| A | 旧正式包 → Next 当前版 → 退出旧版并卸载 → 检查 Next → 卸载 Next | 两版同时可用。旧版卸载后 Next 的进程、入口、配置、历史和登记完整，旧程序及旧启动项移除，旧用户数据保留 |
| B | Next 当前版 → 旧正式包 → 退出 Next 并卸载 → 检查旧版 → 卸载旧版 | 反向安装互不覆盖。Next 卸载保留其配置和成功命令历史，旧版进程、托盘与热键继续响应，旧程序与登记未变 |
| C | 旧正式包 → Next 早期夹具 → Next 当前版 → 再试降级 → 分别卸载 | Next 运行时尝试升级或卸载应返回 10 并保持不变。退出后升级保留设置、历史与登录启动值，降级应返回 13。旧程序、设置、快捷方式与登记始终未被改动 |

- 在 A、B 中分别采用相反启动顺序。启动前用固定路径、PE 版本和预检中的载荷 SHA256 验证已安装的程序。每个版本都经托盘菜单打开设置、检查可用、二次启动验证仍只有一个主进程且不抢焦点。使用两套可区分的合成外观设置，记录自有程序和数据文件的标识与 SHA256。切换另一个产品的设置或安装状态前后比较，避免把本版正常追加的历史或日志误判为交叉写入。
- 在来宾内只使用合成无敏感内容的前台窗口，确认旧 Alt+A 与 Next Alt+Space 分别响应。用 Next 的快捷键录制验证冲突提示和恢复。不得启用联网服务、登录真实账户、输入凭证或导入旧数据。涉及真实产品被动选区或剪贴板读取的场景，只能在完全隔离且初始为空的来宾内进行。
- 在旧版卸载前由旧版自己的托盘正常退出并确认进程不存在。对 Next 也采用托盘退出，除矩阵 C 的明确占用保护检查外，不在目标程序运行时卸载。分别确认对方程序仍能使用、各自二次启动不干扰对方，卸载后保留的数据摘要未变化。可在来宾中重新安装同一已验证包并确认设置复用，再正常退出和移除。
- 每个检查点记录场景、真实包 SHA256、阶段、退出码、应用版本和安装器版本、产品 ID、数据摘要是否保持、是否通过、失败原因类别和回滚结果。实际运行前只登记“未覆盖”。发布包签名信任、旧版自身跨版本升级、勾选清理用户数据的破坏性路径、机器级安装和在线功能均无法从本矩阵推断。

## 专用离线控制台

[控制台模板](console.ps1.in)、[来宾入口](paired.ps1)和[回执复核](recheck.py)将上面的操作串联起来。它们只适用于平台已经确认并可回滚的空白 Hyper-V 专机。不在主机或现有账户调用入口。用以下命令在普通开发环境检查脚本、编译原生辅助程序、运行合成输入测试。不会启动安装器或应用。

~~~powershell
pwsh -NoProfile -File scripts/coexist/guest/check.ps1
~~~

### 准备介质

1. 控制器核对离线专机、关机快照、共享与重定向关闭、普通本地账户、独立系统盘和受限的测试证据目录。当前套件使用 Windows 11 26200 x64、非增强会话的 Explorer、单个 96 DPI 显示器和[检查点文档](CHECKPOINTS.md)定义的匿名账户。A、B、C 可以共用一份只读介质。每次启动前先独立回滚。F、D、H 分别使用只含本场景的介质。登录测试的三次开机共用一份按 L、M、N 顺序绑定的介质。
2. 编制 UTF-8 `files.json`。顶层的 `run` 是匿名代号，`scenarios` 是场景字母数组。`legacy`、`previous`、`current` 为相对于介质根目录的固定安装器路径，使用正斜杠。`files` 数组每项为 `name` 和 `sha256`。从经审查的输入生成完整清单，使用大写十六进制摘要。每轮介质另含只读预检 `target/proof.json`，由宿主以三套包和独立的元数据摘要生成。安装器、校验清单、Next 两个元数据文件、当前版已封装的应用、项目版本、模板、安装复核依赖和受控运行时都列入清单。介质卷标 `LEXIFTQA`。
3. 对模板的五个固定标记作字面替换。`@RUN@` 用匿名代号，`@PROOF@` 和 `@MANIFEST@` 用上述两个文件的大写 SHA256。除 D 外，所有场景把 `@DEFAULTRECEIPT@` 与 `@DEFAULTINSTALLER@` 替换为空串。仅在已经获得独立的本轮合成数据清除授权、审查通过且 F 对同一安装器完整通过后，D 才能填入该次 F 复核的 `receipt_set` 与 `current`，小写十六进制。摘要不能替代用户授权。
4. 控制器独立固定生成的 `console.ps1`、完整介质、运行时归档和可执行文件摘要。以只读光盘装入来宾。隔离控制器通过 PowerShell Direct 再次检查系统版本、启动状态、重定向与共享关闭。仅给本轮专机配置受限的运行时目录 `LXQ-<run>`，位于系统盘根下，其中 `sh` 为 PowerShell 7，`py` 为 Python。按安装前后双重摘要验证控制台脚本及运行时，不修改脚本执行策略。
5. 在普通交互控制台用该目录的 PowerShell 运行同目录下 `console.ps1`，传 `-Scenario` 和 `-MediaRoot`（光驱盘符，含冒号）。入口在全新测试目录复核清单、二次预检、空白状态并切换到[文件操作](paired-files.ps1)、[窗口操作](paired-desktop.ps1)、[场景次序](paired-sequence.ps1)或[交互卸载](removal.ps1)。仅在该来宾内读取合成文件。[保留检查](retained.py)以不可变只读模式检查历史和设置。进程退出后回滚，不从真实用户数据补充夹具。

### 专项流程

- J 只能在单场景介质和专机空白快照运行。[系统专项](system.ps1)核对工作区 Release 测试日志中翻译和平台的测试程序，分别使用 `target/controlled/vault.exe` 和 `target/controlled/platform.exe`。介质清单和控制器分别固定两份程序的摘要。只运行列出的六个完整名称，每次必须恰好一项通过且退出后临时目录为空。合成凭证只使用测试中新建的随机引用，禁止枚举其他条目。先核实临时测试和清除授权，禁止在已有账户执行。托盘恢复的通知只发给测试窗口，Explorer 实际重启另验 H。
- H 依照 A 在专机上同时运行两版。从已验证的交互会话通过 [Restart Manager 夹具](GuestShell.cs)重启 Explorer。核实原进程退出、新进程的签名、位置、会话、PID 和创建时间。验证两个托盘图标、键盘菜单、快捷键实际归属及后续卸载。只有系统 Explorer 的身份按微软签名和系统路径核对。产品文件仍必须单链接。
- F 可另跑一次 `-BriefReader`。由[读者夹具](Removal.cs)核对本轮许可文件，以阻止删除共享的方式打开，检测到第一个已安装文件移走后再短暂保持。只接受实际观测到占用时长、默认保留成功以及回滚成功的记录。常规 F 与该轮分别留档。D 只使用普通 F 的同包保留证据，另需取得专机内本轮合成数据清除授权。
- [登录验证](signin.ps1)要求专用普通测试账户能在连续三次开机时登录同一用户，来宾期间保持断网。控制器先核对当前会话和安装进程。L 使用前序包，从真实设置开启登录启动，保存合成偏好和历史，并在系统凭证管理器内[创建本轮独有的合成条目](GuestCredential.cs)。确认非空目录升级被拒绝，再迁移到含中文和空格的空目录。退出全部测试进程并正常关机。
- M 由 Windows 登录时启动产品。控制器先独立核验新系统会话、普通账户、唯一进程、路径、完整参数和启动时间，连续至少三次观测通过后再启动脚本。脚本验证没有可见产品窗口、托盘可用、快捷键和设置可用，关闭登录启动，再用托盘退出。控制器核对无残留，正常关机。
- N 再次由控制器确认新会话。等到 Explorer 已运行至少 50 秒，至少检查八次确认无产品进程，再启动脚本核验启动值为空、快捷键可用及默认保留卸载。M、N 都需比对 L 迁移后所有程序文件和快捷方式的身份摘要。按阶段核实合成凭证仍可读取，不导出凭证内容。三段全部结束才回滚空白快照，失败也必须回滚。禁止跳过 L 单独运行 M、N。
- 现行 M 阶段在关闭登录启动前先验证一次实际拒绝权限的失败。仅在已审查的空白、可回滚、断网测试机和当轮普通账户中执行。仅针对该账户的 Run 键做短时拒绝设置值，预先保存访问规则，先确认可写，变更后独立确认拒绝写入。检查程序错误反馈、开关状态和旧启动命令。无论结果如何都在 finally 中恢复并比对原权限，再确认可写。失败必须回滚专机，不在其他用户或主机使用。复核当前脚本产生的 L、M、N 时另传 `--startup-denial`，历史上未运行此项的记录不得追加该参数。
- 单独的注销验证使用相同 L、M、N 操作。首次仍从空白快照开机，后两次登录改为仅注销本轮普通账户。控制器在调用 [WTSLogoffSession](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtslogoffsession) 前，核对专机及交互会话、Explorer 的归属和[关联登录会话](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-sessionprocess)。注销后须确认原外壳已退出，系统启动时间相同，交互登录标识不同，自动启动的应用与新外壳属于同一个登录会话。用 `--case L --logoff` 独立复核，不能与正常关机的记录混合。
- 常规安装与升级 I、单独授权的双样本迁移 E、三种向导语言选择 G 走[安装专项入口](../../installation/README.md)，不向双装模板传这三个参数。G 检查系统默认、强制简中和强制英语，使用独立语言证明包和正常安装包，核对三页布局及取消后未落盘。目录页保存图像前必须遮挡路径。

### 专机记事本选区

仅在已恢复空白快照的单场景 A 光盘中，将 [记事本探针](notepad.ps1) 和 [进程身份检查](GuestNotepad.cs) 两份文件同时纳入原有摘要清单。单独缺失一个、重复文件、不同场景或多场景介质都拒绝。先安装两个包，卸载旧版，再以已测试的普通账户重开 Next。来宾须断网、无共享盘、不重定向剪贴板，且桌面上没有运行中的记事本。

在专机本轮目录生成一份两行中英文文本。核实 Windows 自带入口的签名、任务所属账户会话、进程、前台窗口、文件名及测试正文。商店应用检查 [Windows 包系列身份](https://learn.microsoft.com/en-us/windows/win32/api/appmodel/nf-appmodel-getpackagefamilyname)，传统桌面版检查原启动映像和进程。来源需实际公开所选范围及[可见矩形](https://learn.microsoft.com/en-us/dotnet/api/system.windows.automation.text.textpatternrange.getboundingrectangles)。不与用户数据目录相连，也不自动跳过首次启动或权限对话框。

- Ctrl+Home 和 Shift+End 选中第一行，按 Alt+Space 唤起正式面板。搜索框先获得焦点，未展开时不显示正文。Tab 后比对预览末尾的完整选区，排除第二行。两次 Esc 依次关闭预览和面板，复核原窗口焦点与选区。
- 按 End 清空选区，第二次打开面板。确认保留手动获取入口，至少 1.2 秒内不出现旧结果。退出后检查插入点、文件内容、来源窗口关闭及 Next 进程。
- 在各步骤观察[剪贴板序列号](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber)及 CF_BITMAP、CF_DIB、CF_DIBV5 是否可用。仅比较前后状态，不打开剪贴板，不发送复制或粘贴指令。延迟渲染可能使版本变化推迟，不能由此证明任意格式的内容始终未变。
- 宿主复核增加 `--case A --first-run --notepad`。回执仅含阶段、布尔值和耗时。未携带这四条回执的历史 A 不能作为记事本实测证据。

### 离线叠层截图专项 Q

仅通过[普通程序入口](program.ps1)在专用 Windows 来宾内运行 [Q](scene.ps1)。介质只能包含本轮 Q。采用与 K 相同的环境、产品身份、初始空白和关机回滚检查。宿主的[检查脚本](check.ps1)只编译辅助类并调用[合成像素测试](scene-check.ps1)，不会创建桌面场景、启动应用或打开剪贴板。

- [四个真实顶层窗口](GuestScene.cs)分别为底色、完全被挡的窗口、前景实色窗口和恒定 128 透明度的叠层。只在此专机的单显示器 96 DPI 会话取固定 384 × 224 区域。用 [BitBlt 的 CAPTUREBLT 标志](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-bitblt)取独立参考，先逐像素比对几何与理论混色。[叠层混色](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setlayeredwindowattributes)允许每个通道 1 级舍入差异。
- 确认剪贴板仍空。Alt+S 冻结屏幕后移走三层并实拖同一区域，按 UIA 核对尺寸和复制入口。点击一次复制，验证焦点返回、覆盖层销毁和区域恢复底色。对[同一个稳定的剪贴板版本](SceneClipboard.cs)[读取](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboarddata) PNG 和 DIBV5，按格式各限 1 MiB，解码前限定 PNG 图头及像素大小，独立检查 DIB 头及上下方向，GDI+ 解码后[比较](SceneImage.cs)全部 86,016 个像素。两份图像都须逐字节匹配冻结前的实际参考颜色，Alpha 必须为 255。
- Alt+Space 打开面板。Tab 前不展开，按下后检查图像来源和尺寸，Esc 分层收起、回焦，应用退出期间版本不变。不导出原始剪贴板内容或屏幕图像。用 `--case Q` 独立复核五项事实和程序身份。矩形框选按可见桌面验证，不据此推断逐窗点选、其他 DPI 或 H.264 录制结果。

### 离线剪贴板历史专项 K

仅用于已核实的独立 Windows 11 测试机。以单场景 `K` 制作光盘，启动前确认新的空白快照、普通账户、无网络、无重定向、无共享盘和空剪贴板。校验[控制台](console.ps1.in)和包摘要。使用本轮 Next 设置包对应的普通程序。全程不安装软件，不操作宿主剪贴板或旧版数据。测试完成后关机，恢复空白快照，再核对差分盘与光驱。

在安装检查工具清单外包含 [专机入口](history.ps1)、[控件与线程观测](GuestHistory.cs)、[固定样本](GuestSamples.cs)、[背景窗口](../../background/Entry.cs)、[快捷键辅助](../../background/fixture.ps1)和[历史控件读取](../../history/controls.ps1)。仅经授权的离线控制器可启动，不支持直接在日常桌面运行。主机上只执行 `check.ps1` 编译辅助代码和 `python -I -B scripts/coexist/guest/test_recheck.py` 核对合成回执。

- 首次主动启用前观察两个样本。核验无通知线程、无配置和无存档。启用后有一个通知线程，当前文本进入第一条历史。通知线程和加密写入线程分别核验。只确认可观察到的历史条数，不从去重结果推断读取调用次数。
- 固定样本从空剪贴板开始。[打开剪贴板](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-openclipboard)后、清空前核对本轮窗口和版本。后续仅允许替换连续的本轮内容。按 [Win32 数据所有权](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setclipboarddata)交付内存。外部写入即终止，不重试发布。
- 分开验证 [Windows 排除标记](https://learn.microsoft.com/zh-cn/windows/win32/dataxchg/clipboard-formats) `ExcludeClipboardContentFromMonitorProcessing`、`CanIncludeInClipboardHistory` 与 `CanUploadToCloudClipboard`。本产品对后两者值为零均不采集。分别比对加密文件与窗口行，随后用普通第二条文本验证仍能接收。所有正文均为本轮固定合成文字。
- 在设置中暂停记录，确认通知线程退出。再次写入后重开程序。用测试账户经 DPAPI 读取本轮历史文件，核对两条内容、顺序和条目身份。只读与密码输入框应拒绝粘贴并保持空白，焦点与剪贴板版本不变。可编辑目标必须实际收到一次 Ctrl+V 和完整多行文本。
- 宿主复核使用 `--case K`。要求 12 项有序反馈、两次启动及源程序摘要。只向宿主传递固定阶段、计数和判断结果，不传正文、文件路径或用户输入。

### 复核

对于每轮，控制器将步骤结果、首次还原、运行、回滚及独立关机复核分别保存到同一私有目录中的五份 JSONL。主文件以场景批次命名，另外四份在扩展名前依次加 `a`、`b`、`c`、`d`。逐行保存整数秒数 `seconds`、事件名 `state` 和结构化 `detail`。普通用户的 `signals.jsonl` 仅提取符合字段约定的完整行，存入运行记录的 `console` 事件。控制器禁止把原始屏幕、正文、真实路径或任意诊断文本并入验收结果。失败记录不补写为成功。

~~~powershell
python -I -B scripts/coexist/guest/recheck.py --case B --run $runId --proof $absoluteProof --proof-sha256 $proofHash --disc-sha256 $isoHash --snapshot $snapshotId --cycle $absoluteCycle
~~~

A 的新增首启检查在旧版及其合成配置已就位时启动 Next。核验首次提示不激活、不拦截操作、显示 4.3 至 7 秒，边距与工作区缩放匹配。只读检查默认主题、强调色、语言、面板和标注快捷键、提示标志及空历史。数据库尚未创建和已经创建但无命令分别用两个互斥布尔值记录。旧版卸载后，Next 用无参数入口重开，观察至少 6 秒并在第一实例仍运行时再发起两次正常启动与一次后台启动。核对未重现提示、重复进程正常退出及前台未变。

新一轮 A 复核传 `--case A --first-run --about`，要求完整的首启与重开证据。首次保存外观和启动项后，进入已安装程序的「关于」。将实际显示的版本核对至工作区、安装器、文件版本、产品版本、卸载登记和当前程序，另查三个外部链接的名称、可聚焦和位置，不打开链接。回执只保留版本与程序摘要、数量与布尔断言。记事本专项另加 `--notepad`。历史 A 允许只复核原有断言，缺少新项的旧回执不能证明已覆盖。

L、M、N 合并传 `--case L`，三次启动必须属于同一轮。H 用 `--case H`。J 用 `--case J`，另传独立核对的 `--vault-sha256` 和 `--platform-sha256`。仅注入短暂占用的 F 另传 `--brief-reader`。G 另传 `--proof-zh` 和 `--proof-en` 对应的证明包摘要。D 另传 `--default-receipt`，来自同包 F 的独立复核。E 是[扩展迁移](../../installation/extended.ps1)的独立流程，仅适用于已验证的两个样本，不走双装入口。验收脚本核对控制器报告的结果和顺序，不能从日志本身独立证明真实平台的隔离。

## 离线模型控制介质 U

U 只使用独立的[翻译验证](../../translation-service/README.md)，不运行安装器、旧版或产品常驻程序。只允许无网络的专用来宾测试账户及单场景清单。已确认获得使用权后，单独在宿主检查官方运行时归档、程序签名、GGUF 和本次测试程序的摘要。控制器校验每个输入和介质清单后调用专用脚本。结果只用于评估 LM Studio 模型归属、翻译和取消恢复，不得算作共存安装或卸载凭据。结束后保持原有受控关机与空白检查点回滚要求。

# 正式旧包与 Lexift Next 双包验证

[文件检查点与合成预设](CHECKPOINTS.md)补充下面的 A、B、C 三条流程，并把另行授权的独立清理场景 D 单独记录。此工具不执行安装、卸载、清理或快照操作。文件校验结果不能代替真实来宾交互和平台隔离证据。

**状态为来宾流程待实测。** 这里提供离线包身份检查和专用 Windows 11 测试来宾的回归步骤。预检成功只证明输入文件符合已核对的版本与摘要，不能证明已经完成安装、共存、升级或卸载。原生隔离源码副本的证据见[上级说明](../README.md)，两组结果分开登记。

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

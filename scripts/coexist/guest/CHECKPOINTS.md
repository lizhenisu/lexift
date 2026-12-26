# 来宾文件验收与合成预设

各场景实际结果见[部署记录](../../../.agents/work/deployment-results.md)。[checkpoint.py](checkpoint.py)在已获准的专用 Windows 来宾中采集固定文件的存在性、摘要和匿名身份，复核每次操作前后的变化。它核对六个合成偏好文件，不读主配置、历史库、注册表或凭证。它不运行安装器或应用，不枚举用户目录，不执行文件写入或删除。原生操作、隔离和回滚由验证控制器独立完成。

## 快照与输入

1. 遵守[双包验证的全部准入和回滚条件](README.md)。只在可还原、与真实账户完全隔离的 Windows 11 x64 空白快照运行。准备 Python 3.12 或更高版本、PowerShell 7.4、一个普通本地账户、独立交互控制台、能正常使用托盘和快捷键的 Explorer。控制器确认网络、共享目录、宿主剪贴板、增强会话、重定向驱动器、云同步和拖放均已关闭。保留匿名快照编号、系统构建号、非管理员身份与恢复结果。没有可信平台证明时停止。
2. 文件采样助手仅支持专用账户 `LxGuest-<run>`。其中 `<run>` 是控制器给这组快照分配的 10 位小写十六进制代号，不能含个人信息。对应的目录须为 `C:\Users\LxGuest-<run>\AppData\Local`，不得重定向。先由控制器核实来宾的实际账户和所有固定位置。助手不会从宿主环境变量推导路径。名称匹配也不能证明虚拟机隔离。已有账户和其他位置沿用原准入规则，不能通过改名、目录链接或映射磁盘放行。
3. 使用受信任的只读介质带入本目录、[六个模板](samples/)、原版固定包与 SHA256SUMS.txt、Next 包及其 .exe.json 和 .exe.sha256。控制器从独立、可信的构建记录取得 Next 安装器摘要和 .exe.json 原始字节摘要。C 还需要独立的前序升级夹具及同样两项摘要。两套程序必须来自已审查的发行构建。脚本不认可语言证明包或测试入口。
4. 在控制器及来宾分别按[包预检](README.md)重新计算。用于文件检查点时，除原有参数，传 `--next-record-sha256`，提供前序夹具时同时传 `--previous-record-sha256`。以受信任的控制器结果为基准，比对完整 UTF-8 JSON 字节和独立传入的 SHA256，包含行尾。不能拿来宾现场计算的摘要自行批准输入。
5. 每个场景重新还原空白快照。用只属于本轮的空白证据目录保存独立 JSONL。检查点不传入、导出或打印账户路径。验证只认可本地硬盘或光盘的普通文件，拒绝驱动器映射、重解析点、多重硬链接、文件被替换和错误的检查点顺序。任何异常停止，先保留首次失败记录，再由控制器还原快照。

早期归档 M7 两个已知安装包的部署助手没有 PE 版本和清单资源。必须将它们与重新构建的同版本助手区分，单独记录资源缺失，不得把固定归档摘要比对登记为助手版本或权限清单通过。正式候选不能沿用该归档例外。

## 可重复的文件检查

每轮先确认两版无安装、无活动进程、无配置数据、无快捷方式、无启动登记和卸载项。采集 `empty`。安装 Next 后，在首次启动前由控制器确认程序及安装身份匹配且配置目录为空，以 CreateNew 将六个固定样本的原始字节分别写入新配置目录，核对每份文件的身份、可写性和 SHA256。光盘模板的只读属性不应传给新建的可写样本。不得覆盖已有文件，不得创建与模板中保存路径同名的目录。C 在前序版安装后只放一次，升级后不得补回。D 还须满足下文的独立授权条件。

合成文件包括截图设置、关闭采集的剪贴板设置、路径标签、命名尺寸、物理区域和自定义参数。路径只用于语义验证，不访问、不创建、不输出媒体。样本清单按文件名排序，逐项拼接 ASCII 文件名、NUL、文件 SHA256 小写十六进制和 LF，模板摘要计算前仅将 CRLF 归一为 LF。该清单的 SHA256 为 `d823af691dc6e12bcb90d437dd1e47195ae68de22b4f6661c9cb37a045ca5800`。现场比对使用原始文件字节，换行变化也会失败。

下表里的每一步均独立调用检查点。A、B、C 的启动、界面、热键、二次启动、托盘退出、双向卸载与存活版复测仍执行[原有矩阵](README.md)。每次安装、卸载或重启前重新核对待操作程序身份和所属路径。不要执行注册表中的任意命令，不在真实账户运行，A、B、C 均禁止传清除数据选项。

| 场景 | 连续检查点 | 实际操作与额外要求 |
| --- | --- | --- |
| A | empty → legacy → both → next-survives → retained | 旧版先装，随后 Next。正常退出旧版并卸载，校验 Next 仍在运行且可重启，最后默认卸载 Next。 |
| B | empty → current → both → legacy-survives → retained | Next 先装，随后旧版。正常退出并默认卸载 Next，校验旧版仍可用，最后默认卸载旧版。 |
| C | empty → legacy → older → busy-upgrade → busy-uninstall → upgraded → downgrade → legacy-survives → retained | 旧版和 Next 前序夹具共存。前序程序运行时尝试升级与卸载，分别记录 10、10。正常退出 Next，成功升级记录 0，再试降级记录 13。复测后先默认卸载 Next，再复测和卸载旧版。 |
| H | empty → legacy → both → next-survives → retained | 依照 A，另在两版都运行时重启本轮专机的 Explorer，复核 PID、托盘及按键响应。 |
| F | empty → current → retained | 单独验证交互默认保留。安装当前 Next，放入六个模板，在程序中创建配置及历史。验证默认未选清除，按原状完成卸载并核对八份文件。 |
| D | empty → current → cleared | 新快照只安装当次获准的 Next，加入受控模板。独立验证明确选择清除合成数据后的实际结果。禁止在其他流程中复用。 |

登录 L、M、N 按[控制台流程](README.md)验证迁移后的安装与数据，并单独复核真实开机次序。它们与 I、G、E 均不产生本表的文件检查点。

### 采样与复核命令

在来宾内本目录使用下面的参数。控制器负责把每次**成功**输出的唯一一行 JSON 依序存入本轮的 UTF-8 无 BOM JSONL。新建时拒绝覆盖，后续先核对之前各行。失败输出另存，不能跳过失败继续拼接，也不能复用另一快照记录。

~~~powershell
$baseArgs = @('--case', 'C', '--run', $runId, '--proof', $proof, '--proof-sha256', $trustedProofSha256)
python -I -B .\checkpoint.py @baseArgs --guest-local $guestLocal --stage empty
if ($LASTEXITCODE) { throw 'Guest preconditions failed' }
~~~

除 `empty` 外，每步提供之前所有成功记录的文件 `--prior $ledger`。每个仍有 Next 安装的步骤，都由控制器独立读取 HKCU 64 位卸载登记里的 UninstallerSHA256，并传 `--registered-uninstaller`。无 Next 时省略。只有 C 的四个操作结果需按上表传 `--reported-exit`，取自控制器对本次进程的实际观测。特别是运行中的卸载拒绝，按[现有安装验证说明](../../installation/README.md)区分启动器和实际卸载进程的返回码。

~~~powershell
# 示例仅对应 C 已按顺序完成 empty、legacy、older 之后的运行中升级拒绝。
python -I -B .\checkpoint.py @baseArgs --guest-local $guestLocal --stage busy-upgrade --prior $ledger --registered-uninstaller $registeredHash --reported-exit $observedExit
if ($LASTEXITCODE) { throw 'Checkpoint failed' }
~~~

完成整轮后，复核模式不接受来宾目录，只复核有序记录、控制器绑定的包证明和模板。

~~~powershell
python -I -B .\checkpoint.py @baseArgs --verify $ledger
if ($LASTEXITCODE) { throw 'Incomplete or inconsistent file evidence' }
~~~

助手逐步验证已安装的程序、Next 许可与第三方声明、卸载程序、六个预设及其文件身份。旧卸载器由安装时生成，脚本仅核对同一次安装期间身份和摘要未改变，首次来源仍须另核。Next 注册摘要和四个退出码均为控制器输入，不是脚本独立读取的证据。程序自己的配置、SQLite、启动项、快捷方式、单实例、快捷键、托盘和实际进程路径仍按原矩阵另验。检查点不证明签名信任、真实隔离或回滚。只有外部证据齐全且这些记录一致，才能评价整轮结果。

## D 的额外限制

D 仅用于明确授权清除**本次合成样本**的独立来宾，不能由执行 A/B/C 或进行包预检推定授权。仅使用包含严格偏好文件识别修复且经重新审查的当前构建，禁止使用早期归档。先在独立快照以相同的安装器通过 F，并复核对应的回执摘要。F 和 D 均从空白快照开始，手动授权只适用于本轮合成配置、成功命令历史和六份模板。D 不运行旧包。控制器需逐项确认空白初始状态、本轮创建文件的完整清单、身份、摘要、无链接、无真实数据、无任何运行实例、卸载目标及其登记完全匹配。任一不明即停止。仅在这些条件满足时，通过本次安装的交互卸载向导确认默认未选中，再明确勾选清除选项。助手不执行勾选或卸载，不授权任何删除，也不接受静默清理参数。等候卸载进程和临时副本退出，再检查安装目录、登记、快捷方式、启动项和数据目录均已消失。

[安装迁移回归](../../installation/README.md)中的 Extended 仍只认可其原有的两个受控文件，不得为运行 D 向其中增加文件、跳过检查或改变清理范围。

## 离线控制

~~~powershell
python -I -B .\test_preflight.py -v
python -I -B .\test_checkpoint.py -v
python -I -B .\test_recheck.py -v
~~~

包预检使用内存中的角色、清单与压缩数据。检查点和回执复核使用合成文件、模拟事件和负控。三套测试均不访问真实安装或来宾状态。[部署助手测试](../../../crates/deploy/src/profile/tests/preferences.rs)另用真实 Rust 数据类型识别相同六个模板。必须单独运行并记录该测试，不能由 Python 控制推断 Rust 或实机通过。

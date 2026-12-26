# Windows 部署与数据清理

以[第一阶段安装记录](m7-results.md)和[安装事务决策](../notes/implemented/architecture/2026-12-14-user-install-transaction.md)为基础。2026-12-19 的专项验证只针对部署助手、数据组件和向导编译。正式安装包的默认、明确清除、升级、换目录、新旧共存、退出复验与回退尚未完成。

## W-12、W-17

- `8b53030` 的独立索引树 `21083161c035c5295b0506366bc8a2016bb0464a`，证据位于 `target/integration/purgeQA41-*.log`。格式、全目标全特性严格 Clippy、默认全目标检查、笔记校验、文档链接和对照矩阵通过。部署、存储、翻译、历史和 OCR 的 Release 测试 101 项通过，9 项忽略。其中两项已在独立进程中单独执行。其余为 OCR 的独立验收项，保留原有结果和复测要求。
- `purge01.log` 中部署、存储、翻译共 66 项通过。有正常提交、默认保留、登记失败后回滚与重试、同时改写日志、损坏封装、未来版本、外来硬链接、修改过的模型、未知文件、用户导出及模拟旧版路径。使用临时文件和内存凭证替身。强制结束进程时仍可能需要人工恢复。
- `purge-vault-win01.log` 在 Windows 当前账户下为临时目录生成两个独立随机目标，仅写入合成测试值。预检、撤销、模拟外部事务失败、原值恢复、再次提交和确认两个目标不存在均通过。未枚举目标，未访问真实账号和环境变量。真实 Windows 凭证库不是内存替身，当前账户也不能算独立 Windows 用户环境。
- `purge-nativepacks01.log` 在新的临时目录安装基础和韩文两个已固定内容的离线包。第一次模拟登记失败，重新创建资源对象后完整检查两个包均就绪。第二次确认移除已核验的 11 个文件及空目录。真实离线包，未加载已有应用数据。
- 安装程序向导清除项默认关闭，明确清除时列出偏好、记录、翻译凭证和 OCR 资源。退出码 18 表示数据校验或清理出错。对[SQLite 数据库和日志格式](https://www.sqlite.org/fileformat2.html)及[共享内存头](https://www.sqlite.org/walformat.html)采用表定义、版本、长度和标识校验。无主数据库时不清理旁路文件。历史归属检查只读取密文封装和摘要，不解密。未知目录不递归。三种语言设置的 NSIS `/WX` 语法检查在 `installer-syntax41`，用许可文件作为输入，仅检查脚本，未运行该产物。正式包需重新执行[发行审计](../../scripts/distribution/README.md)和[安装脚本](../../scripts/installation/README.md)。

## 专项复跑

精确指定测试名，不批量运行忽略用例。OCR 测试要求当前进程的 `LEXIFT_OCR_CASE` 指向本仓库 `target/m9/ocr/` 下含两个已校验离线包的 32 位十六进制测试目录名。凭证用例仅在允许写入两条随机临时合成 Windows 测试记录的环境执行。

~~~powershell
cargo test --offline --release --locked -p lexift-translation --lib -- --ignored --exact store::tests::removal::temporary_wincred_purge_uses_only_the_new_profile_and_restores_on_failure
cargo test --offline --release --locked -p lexift-deploy -- --ignored --exact profile::tests::both_ocr_packages_survive_rollback_and_retire_on_explicit_success
~~~

## W-08 程序清单与长路径

2026-12-19。检查 GPUI Kit 链接所得的实际清单。原先已包含 asInvoker、uiAccess=false、PerMonitorV2、旧版 DPI 声明、SegmentHeap、Common Controls v6 和 Windows 10 兼容声明，缺少长路径声明。最小程序用第二个链接器清单时资源 ID 发生冲突，见 `target/integration/manifest-minimal01/build02.log` 的 CVT1100 / LNK1123。

[打包脚本](../../scripts/package-windows.ps1)调用 [Windows SDK 清单工具](../../packaging/windows/manifest.ps1)，只在独立副本添加长路径声明。原 Cargo 产物与编译指纹必须继续通过独立静态审计。先比较 PE 头字段、区段、图标、版本、清单结构与权限，再把最终载荷的 SHA256 交给 NSIS。保留原产物和合并后的两个摘要。现有 M7 安装程序和已归档主程序均未改动。

| 验证对象 | 结果 |
| --- | --- |
| 第 42 轮测试主程序的打包副本 | `target/integration/manifest-proof01/`，5 个非资源区段和 11 项其他资源一致 |
| M7 普通 Release 归档的打包副本 | `target/integration/manifest-proof02/`，6 个非资源区段和 11 项其他资源一致。已有文件的目标目录被拒绝 |
| 两份副本 | [离线检查](../../scripts/distribution/test_manifest.py)各 4 组通过，覆盖代码与图标变化、尾部附加数据、权限、清单必填项等。Windows 用只映射资源的方式读取两份应用清单，均与独立解析的 SHA256 `5589982F5AB89D1A2133EFCCD0D94B68DA22DCE69CB89A8A5857D7A17098A2C9` 相符。把预期清单摘要换为全零时均被拒绝 |
| 旧包兼容 | `target/m7/installation/20261219T174503.9798136Z` 核对 M7 现版及前序、空闲安装身份。仅预检，未启动安装程序 |
| 长路径实际读写 | `target/integration/longpath01.log` 的常规绝对路径发布失败，`longpath02.log` 定位 Win32 206。为长路径先做词法规范化再转扩展格式，保留既有扩展路径和未改动的短路径。`longpath03.log`、`longpath04.log` 复验通过，文件测试 12 项。独立临时目录长度大于 320 个 UTF-16 单元，中文及非 BMP 文件名原样。两种格式均完成新建、取消、工作线程替换、更换后旧批准拒绝、重新批准和覆盖，检查图像字节及目录内仅有预期成品 |

未更改 Windows 长路径策略。259 / 260 边界、点段、斜线、扩展 UNC 和非法输入有自动化转换测试，没有访问网络共享。安装程序目录长度限制独立于文档路径。本轮不计入新版安装、升级、交互式文件对话框或所有应用窗口 DPI 验收。需对新的实际发行版本重跑联合依赖审计、安装前及安装后资源检查、成品和共存流程。

## 12 月 19 日联合发行审计

- 首次静态构建输出 `target/m7/packaging/20261219T185321.3030423Z/current/`。主程序的依赖树与产物相符，助手多出 26 个运行时依赖。首次失败和带差异的复核分别在该目录的 `audit.log` 和 `target/integration/preaudit02.log`。原因是一次 Cargo 调用为两个包合并了图片编解码等依赖。改为分开调用、分别核对，未降低依赖图要求。
- 第二次 `20261219T190456.3668458Z/current/`，助手多出依赖的问题解决。审计停在新增的 ICU 数据。逐项核对助手实际编译输入，有 7 个规范化数据文件、141 个属性数据文件、一个 ort 张量恒等模型及 19 个标准算法标识符。收紧包名与路径，逐个记录摘要。新增 Windows 系统模块和按需加载的 DLL 名称分别检查。OCR 文件不能作为直接或延迟导入。另发现媒体库为直接依赖，尚需验证缺少 Windows 媒体功能的处理。
- `target/m7/legal/20261219T191030.925771Z-0d3dd194d655` 两个静态程序审核通过。主程序 SHA256 `0D3DD194D6559B634C5F89616496D0F81B64B9B378E36498CBEC804382CFBF4A`，助手 `3C6F41C3005C33493B7740BA6477D58529D3195DEDB8CB96374A41565EADFC57`。主程序 356 包、助手 170 包，307 份去重声明，197 项 SVG，35 个直接导入库。首轮负例在夹具中把 ASCII 尾字母及终止符紧贴 UTF-16LE 模块名，形成额外的宽字符。保留 `preaudit03-tests.log`，加入完整 NUL 边界后 `preaudit03-tests-b.log` 十项通过。实际脚本仍继续拒绝两个未知模块。此为中间静态审计，不是最终候选。安装包及安装后核对须单独复测。

- 第三次预检 `target/m7/packaging/20261219T192039.8433330Z` 在 Cargo 读取清单时拒绝重复的试验依赖。隔离适配器准备脚本先前使用相对的 .NET 文件名而 PowerShell 当前位置已切换，造成工作树的清单和锁文件也被改动。确认除该试验的两行配置和来源标识外无其他差异，已恢复并核对两个文件与 HEAD 的 Git blob 完全一致。试验脚本改用绝对路径，三份独立清单的锁定离线解析通过。已核对主工作树没有图形适配器试验补丁。
- `20261219T192201.2001287Z/current/` 静态构建和三个本地 NSIS 包通过。仍为中间 alpha.1，不覆盖早期 M7。自动语言包 SHA256 `785499917E0349B826BDD13641E80BC669737197B4A7FA3760C75DD5D2DC1ECD`，实际主程序 `7308ED56ACE435B7F22923F59956AB2FBB0FFB96C8719CF239FC22F29BD72FE6`，助手 `447D1A940D498C0C6A014404CD111D0C3F5EDDDA9F1A8ADA3F65B75634363E41`。证据 `target/m7/legal/20261219T192331.125827Z-f3ee1a59b5fc`、`target/integration/prepack04-tests.log`、`target/m7/installation/20261219T192409.4325571Z`。实际包 10 项依赖与声明负控、4 项清单对照及空闲身份预检通过。本轮尚未实际安装，源文件仍在开发，正式包必须在固定提交重新构建和验收。

## 可选媒体组件与中间包复验

- 第五次 `target/m7/packaging/20261219T205326.0494024Z/current/audit.log` 在助手检查处停止。引擎与提供程序的文件名会用于卸载时核对可移除的包清单。查看[清理代码](../../crates/deploy/src/profile.rs)和普通、延迟导入表后，允许助手对这两个固定名称做数据匹配。助手禁止引用媒体 DLL。两个程序均拒绝直接或延迟导入这些 OCR 和媒体模块。
- 第六次 `20261219T205948.5535817Z/current/` 的自动语言和中英向导预览包均生成成功。证据 `target/m7/legal/20261219T210012.462607Z-871d48a0bf92`。主程序 356 个第三方包、助手 170 个、去重许可正文 307 份、SVG 197 项。原 38 项导入涉及 35 个库，现 36 项涉及 33 个库，差异为 mfplat 与 mfreadwrite，主程序只保留两项可选名称。助手没有媒体库引用。未发现诊断标识、构建机路径或未分类导入。中间 alpha.1 安装包 SHA256 `F2777E4348E0035890D3FF6E461F635763DEC10D9923A0C2B99EBF558D8D652C`，合并清单后的主程序 `8529B668E133ECF2932313233BB2D49FFBBF936DF4E5CF5AA27D5B8837D85883`，助手 `A7E4F409A0FC6E6C8C241C28F7E6790D814F1890825769BABFF0197739BC4280`。
- `target/integration/prepack06-tests.log` 内 13 项二进制与清单依赖检查通过，接续调用清单对照脚本时遗漏两个路径参数。补齐原始和封装后文件，`prepack06-manifest-retest.log` 四项通过。本轮只做静态构建、打包与审计，未安装。系统组件实机缺失、干净安装、升级、卸载和最终候选包仍需分别验证。

### 第 51 轮源码预检

- `prepack07` 保留在 `target/m7/packaging/20261219T234715.7297837Z/current`。生产主程序和安装助手都已生成，增加 GPUI Windows 本地覆盖后，整理声明的函数误用了未定义的变量，停在 `assets.py` 第 147 行。没有继续生成安装器。改为仅使用参数中已审核的依赖声明，单独测试缺失记录、空说明、已核准变更与普通注册表包。
- 同版重跑 `prepack08` 见 `target/m7/packaging/20261219T235325.2135068Z/current` 和 `target/m7/legal/20261219T235355.326183Z-ea7ad4b2faff`。核对 GPUI Windows 上游压缩包 SHA256 和保留的 20 个文件。改动限于 `platform.rs`、`events.rs`、`util.rs` 和 `window.rs`，另有修改说明。两个本地覆盖目录均对照完整源码摘要与许可。主程序 356 个第三方包，助手 170 个，去重 307 份声明，197 项 SVG 和 33 个直接导入库。诊断入口扫描包含录制笔迹与长图复制测试标识。15 项审计和 4 项清单回归见 `target/integration/prepack08-tests.log`，均通过。
- 原始主程序 SHA256 为 `EA7AD4B2FAFF54ECC26425EFD371B0F1E30C8E961F67D97EA55FC96608DB9EFA`。合并程序清单后为 `7DEAB2B64F258288EDBBE68F0808273C8E77520F9BBA01A17DC948CA914CE42B`。部署助手为 `B088F97D73E1BD3C93853A177DC66A3C143498713A89CA8055BB83D12622028B`，第三方声明为 `2214BBC4287F5E0651D963CE0FD4A6B0AA03DE348EDF00A95C458CC80DBDCB6B`。
- 三份 `0.1.0-alpha.1` 安装包复算 SHA256 与各自侧车文件一致。自动语言 `09866752C8457961CDFA778BB13C958828644DCCBAFE25E857A82ADC08E46B43`，中文向导 `E4B12A34D2F6C73683205E93D60C459551195A0342E6B7D34A93CF87E35C1454`，英文向导 `0D1764A9B1E64B7AB89F6A7E08A6BB476846CEB41C918CDAF4568FE8DE001EB1`。只用于打包流程预检，未安装，未复制到 `dist/`。正式安装和两版共存仍待验收。

## 2026-12-23 · 偏好归属与双包预检

- W-17。初查 [存储信封](../../crates/storage/src/document.rs)只要版本 1 和非空表就接受，可能把无关的同名文档算进用户主动清除范围。现在[部署助手](../../crates/deploy/src/profile.rs)为截图、剪贴板、保存路径、自定义预设、区域集合及自定义参数分别读取真实类型并验证值。验证不跟随配置中的保存路径，原有身份检查、回滚和默认保留不变。助手只新增已有依赖闭包内的直接引用。
- 工作区 Release 定向 `target/integration/r80a-deploy.log` 为部署 24 项和存储 11 项通过，1 项原始资源用例另跑。`extra367-deploy.log` 复测归属、错文件、未知字段、兼容部分旧字段、布局、六个固定来宾预设与回滚等 10 项。另只运行要求本地已钉住 OCR 双包的 `both_ocr_packages_survive_rollback_and_retire_on_explicit_success`，1 项通过，部署严格 Clippy 通过。实际操作限于临时合成数据。
- W-18。原包预检查找压缩块中的任一摘要，错误复用同一块也能通过。现在[只读预检](../../scripts/coexist/guest/preflight.py)核对唯一角色、压缩流校验、不同载荷、PE 版本和清单、产品许可与声明。`older361.json` 与 `newer361.json` 首轮均因找不到 PE 资源拒绝。分别在已钉住的发布字节内核对，`preRoles362.log` 显示 M7 两个归档助手资源目录均为 0，R73 助手资源为 736 字节。两个早期样本同时钉住安装包、主程序与助手的准确摘要，并在报告中标记版本和权限清单缺失。新包无此例外。
- `guest362-units.log` 负控初版漏了合成包的 setup 摘要，补齐后 `guest363-units.log` 为 14 项通过。对已校验的旧正式包分别搭配 M7 试用包和 R73 自动向导，并分别带 M7 前序组合，`older363.json` 与 `newer363.json` 实际只读通过。[来宾文件检查点](../../scripts/coexist/guest/CHECKPOINTS.md)11 个独立合成控制见 `guest371-controls.log`。专用来宾、真实安装行为、共存卸载、签名和正式候选均未在本轮覆盖。

## 2026-12-25 · W-18 源码、载荷与本地交付

本轮按[源码归属与交付决策](../notes/implemented/process/2026-12-25-local-setup-provenance.md)重新构建，未启动任何安装器。版本仍为 `0.1.0-alpha.1`，没有请求交付到 dist，未改动 M7 试用包。

- `target/integration/pkg1141-buildproof.log` 记录源码 4 项测试、[本地分发](../../scripts/distribution/README.md)16 项检查及原安装助手的编译、来源、越界和内存历史检查。分发夹具在独立输出目录验证普通失败时的逆序退回、名称冲突、文件身份和散列，保留已存在的文件。
- `target/m7/packaging/20261225T123713.0634394Z/current` 由 `eac5383` 及本轮未提交修改生成。`inputs_clean=false`，855 项输入的实际字节和相对路径汇总 SHA256 为 `4025D0E508CBE8B366B4B410E0CC328EADA04C8F4BE56D7CD38D8CF4968A9BA3`。编译前后及再检查一致。普通安装器的源码记录 SHA256 为 `DC2CD8BA280D47859188DD8B227FD62D80BA638C97DE3324202F9230ABC33FCB`。记录只说明两次取样状态，不作为构建可复现性或签名证明。
- 安装清单合并前程序 SHA256 为 `5A60B6B99646088E02785B32628ABC8B97C14BCC34002F7664C21F5C88E58A46`。本轮发行依赖检查记录在 `target/m7/legal/20261225T124559.948783Z-5a60b6b99646`。主程序 356 个第三方包，307 份声明，197 个不同的 SVG，33 个直接 DLL 导入。安装助手 170 个包，其中 1 个额外依赖。核对正式包未包含验证专用的光标入口与标记。
- `target/integration/inspect1196-verify.log` 的清单、载荷、发行审计与源码身份测试各 4、5、17、4 项通过。独立读回 `inspect1196-payload.json`。三份安装器各 10 项，只有卸载器的字节不同。合并清单后的应用均为 57,513,984 字节，SHA256 为 `77EF8264E3B7ED8E6BF2E0B8A3CFB21431B1D0C4F0A2E616567185BAB2E143B7`。部署程序均为 3,379,200 字节，SHA256 为 `19521EE8207BC7D4ABE53497EEAF28ADC9284BD8CBDDC7EF532CCEAE90266C91`。

| 向导 | 字节 | 安装包 SHA256 |
| --- | ---: | --- |
| 跟随系统 | 23,171,409 | `044EE12B3A65B25BA9FFE6198F62C67D6D076ED56B7C6A682DE4593993411941` |
| 简体中文 | 23,171,453 | `0FFB49379DB2B72BDD797A84B25E7E88C1376BF6920A40700BDAAC806B7921B6` |
| 英语 | 23,171,460 | `6DEBB60D80550AE68E608DC08D66CA395D24AF39D2DB688319385A5876197223` |

[只读预检](../../scripts/coexist/guest/README.md)同时核对旧版 rc.18、前序 alpha.0 和本次普通安装包，预期载荷通过，见 `target/integration/inspect1196-guest.json`。Windows 报告普通包未签名。未验证来宾隔离、系统信任、真实并存、安装、运行、升级或卸载。候选须从附带完整证据的干净提交另行构建、核对和实机安装。

## 2026-12-26 · W-17 清理命令数据库前核对真实架构

- 旧逻辑只检索首页的建表语句。合成数据库另有一张表时，即使产品表原样保留，也不能把整个文件认作仅属于应用。测试 `target/integration/layout1340-page.log` 的 512、1,024、4,096、32,768、65,536 字节页均可复现。随后 `purgered1341-red.log` 两项 Rust 测试证实额外表和失去有效指针的建表文本均会被原版本接受。始终使用合成数据库，没有执行用户目录清理。
- [识别实现](../../crates/storage/src/history/identity.rs)按 [SQLite 文件结构](https://www.sqlite.org/fileformat2.html)核对同一文件的实际长度、页数、首个活动单元与唯一表定义。若有未合并的写前日志，检查帧的累计校验和架构页。默认保留数据。只有显式选中清除才检查这些文件，无法确认、非预期架构、损坏或过大的写前日志均不予清除。该检查用于判断文件归属，不验证全部用户数据行。详见[安装事务](../notes/implemented/architecture/2026-12-14-user-install-transaction.md)。
- R120 的 `r120a-database.log` 包含 26 项部署、11 项存储单元、7 项命令历史、5 项清理识别和 8 项设置，共 57 项 Release 通过。测试八种页大小、截断、错位、真 WAL 与未合并的额外表。不能认领时整次清理终止，设置、数据库与内存凭证均保留。另从本机构建原先忽略的双包测试，按完整名称单独执行 1 项。两个已验证 OCR 包在故障回滚后都仍可用，随后只对同一临时目录进行明确清理，见 `purge1345-rollback.log`。该测试没有运行向导或操作真实凭证。
- `r120a-fmt.log`、`r120a-normal.log`、`r120a-lint.log` 对应工作区格式、默认及全特性所有目标严格 Clippy，三项通过。应用受控 Release 104 + 2 项通过。R120 测试程序 SHA256 `E1B026DF8DBD2A97547A0DFF6633107637FE492A63E8B83E79354EFCC322B29F`。完整安装器与可恢复来宾内的正式两版操作仍须独立验收。

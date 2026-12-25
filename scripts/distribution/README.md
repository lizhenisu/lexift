# Windows 发行依赖审计

只读核对已经构建好的 x64 Release 主程序及可选的临时安装助手。脚本不编译、不启动产品、不联网。需要 PowerShell 7.4、Python 3.11 或更高版本、匹配的 Rust 工具链及 Cargo 离线缓存。程序集、对应指纹与 rustc 的依赖记录必须仍在同一个原始构建目录中。开发机与 CI 应使用同一份锁文件。

## 使用

在根目录调用。传入预期的两个 SHA256 确认本次待打包文件。只核对应用时可以同时省略两个 Deploy 参数。启用安装助手的发行包必须包含两个程序的联合声明。

~~~powershell
$build = 'target/windows-static/x86_64-pc-windows-msvc/release'
$check = @{
    Binary = "$build/lexift-next.exe"
    ExpectedSha256 = $expectedAppHash
    DeployBinary = "$build/lexift-deploy.exe"
    DeploySha256 = $expectedHelperHash
}
pwsh -NoProfile -File scripts/distribution/audit.ps1 @check
if ($LASTEXITCODE -ne 0) { throw '发行依赖审计未通过' }
python -I -B -X utf8 scripts/distribution/test_audit.py
~~~

负控脚本默认核对上面路径中的主程序。使用其他路径时通过环境变量 LEXIFT_AUDIT_BINARY 指定。负控在内存副本上修改 PE 字段和测试标记，并验证错误哈希在写文件前被拒。

输出位于 target/m7/legal/，每轮完整记录均有时间和摘要前缀目录。只有本轮命令成功且 audit.json 中的两个程序 SHA256 及声明文件 SHA256 仍与待打包内容一致时，才能使用顶层 THIRD-PARTY-NOTICES.txt。审计中途失败时顶层文件可能仍属上一次成功产出。仅安装该声明和项目自身许可，其他审计结果作为验证证据保留。

- audit.json 记录构建目标、依赖范围、许可例外、PE 导入、资源、路径检查和安装助手的独立包清单。助手只由安装器临时释放，无需应用的图标和版本资源。
- dependencies.json 对应主程序的每个第三方运行时包、原始和规范化的 SPDX 表达式、已核对的许可选项、特性、来源及原文编号。旧版 Cargo 的斜杠选择写法归一为 OR。许可证的其他可选原文仍会保留。
- THIRD-PARTY-NOTICES.txt 以 UTF-8 和 CRLF 写出，按组件索引。正文去重后用固定编号引用。清单还收录工具链随附的 Rust 标准库完整版权材料，因此会包含其他平台的通用通知。

## Windows 程序清单

[打包脚本](../package-windows.ps1)先对 Cargo 原始程序做上面的依赖核查，再在独立副本上[合并清单](../../packaging/windows/manifest.ps1)。[清单检查](windows_manifest.py)要求 x64 GUI 格式，拒绝已签名、未知资源布局、改动可执行代码、附加内容或普通资源变化。比较应用清单时允许 XML 名字空间前缀与分组顺序变化，只允许新增启用长路径的声明。核对 `asInvoker`、`uiAccess=false`、[PerMonitorV2](https://learn.microsoft.com/en-us/windows/win32/hidpi/setting-the-default-dpi-awareness-for-a-process)、旧缩放声明、SegmentHeap、公共控件和 Windows 兼容性。原件不写回。安装器清单的 `cargo_binary_sha256` 对应原审计，`binary_sha256` 对应实际安装文件。使用 `python -I -B scripts/distribution/test_manifest.py <原始程序> <打包副本>` 对两个已留存的文件运行离线故障对照。只修改内存副本。

## 核验边界

从与 EXE 同文件或同内容的唯一输出定位 Cargo 1.100 的编译单元。按指纹实际边关系追踪目标 rlib 排除过程宏、构建脚本与测试图。对比[带目标过滤的 Cargo 依赖树](https://doc.rust-lang.org/cargo/commands/cargo-tree.html)并验证注册表压缩包的锁定校验和，逐项比较发布包与本地编译输入、许可文件。构建图表示可能链接入程序的包集合，链接器会裁剪未使用代码。未来 Cargo 内部布局或依赖许可变化时应先复核脚本，不能自动跳过不认识的记录。

- 上游缺失正文的包单独列出理由和来源。支持选择 Apache-2.0 的发布包使用工具链随附的[完整标准正文](https://www.apache.org/licenses/LICENSE-2.0)。GPUI Kit 和 rust-i18n 同仓多包严格匹配提交号。SeaHash 4.1.0 使用上游[补充缺失 MIT 文件的提交](https://gitlab.redox-os.org/redox-os/seahash/-/raw/3088c5c912b70b586d27bf553fbe964e025a2c89/LICENSE)，其正文与本地带摘要校验的 MIT 文件相同。
- AccessKit Windows 本地补丁依据[维护说明](../../third_party/accesskit_windows/PATCH.md)和原许可。源码内引用的 [Chromium 附加许可](https://github.com/AccessKit/accesskit/blob/f3026222559c7f5f46d8f25cb7404de68eb149f0/LICENSE.chromium)与 [Taffy 的 MIT 原文](https://github.com/DioxusLabs/taffy/blob/d0ab9cf7344d702d2d24774d31e5237bde989c14/LICENSE)按发布提交保存在 licenses/，执行时核对摘要。
- 验证 Lucide 和 Feather 原始声明、可识别的嵌入 SVG、GPUI HLSL 着色器、[SQLite](https://www.sqlite.org/copyright.html) 源码标识、Unicode 与 [IANA 时区数据](https://data.iana.org/time-zones/tzdb/LICENSE)。独立检查字体文件及编译输入，测试和样例字体不应随应用分发。
- 比较静态和延迟导入表，以及可识别的额外 DLL 字符串。核验 GUI 子系统、版本、图标、诊断特性、测试标记和构建机路径。部署时使用路径重映射与[静态 CRT](https://doc.rust-lang.org/reference/linkage.html#static-and-dynamic-c-runtimes)。对于动态版本可能缺失的[微软运行库](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files?view=msvc-170)，不可直接从本机系统目录取文件入包。
- 静态分析无法穷尽运行时加载路径，不能代替 Windows 原生和干净目标机验证。安装器本身的[压缩模块和插件许可](https://nsis.sourceforge.io/License)及其他新增文件需独立审核。发布时还需履行项目许可证中对应源码的分发要求。

## 运行库和安装助手

分别调用 Cargo 构建主程序和临时部署助手。分开核对各自的指纹与目标依赖树，避免[同一调用中的 Cargo 特性合并](https://doc.rust-lang.org/cargo/reference/features.html#feature-unification)将图片编码等依赖带入助手。安装程序随附二者的联合许可。

- 主程序使用 Windows 音频调度、系统证书与身份服务、套接字和媒体组件。检查 [Avrt](https://learn.microsoft.com/en-us/windows/win32/api/avrt/nf-avrt-avsetmmthreadcharacteristicsw)、[Winsock](https://learn.microsoft.com/en-us/windows/win32/api/winsock/nf-winsock-wsastartup)、[Media Foundation 平台](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mfstartup)和[读写器](https://learn.microsoft.com/en-us/windows/win32/api/mfreadwrite/nf-mfreadwrite-mfcreatesinkwriterfromurl)。主程序通过系统目录按需加载 `mfplat.dll` 和 `mfreadwrite.dll`。这两个名称只能作为主程序内的字面量出现，均禁止在主程序或助手的普通、延迟导入表中出现。部署到缺少媒体组件的系统需要额外验证。不得把本机系统 DLL 复制进包。
- [导入检查](pe.py)区分实际导入与可识别的 ASCII、UTF-16LE 字面量。OCR 引擎及提供程序两个名称须对应[可选资源目录](../../crates/ocr/src/assets.json)，作为普通导入或延迟导入时会报错。分开核对引擎及模型下载物。临时助手会用两个 OCR 文件名和相应摘要识别可清理的模型包，禁止实际导入。核对 `optional_ocr_names`、`optional_media_names` 及 `diagnostic_markers`，每次改动原生测试夹具同步复核标识。
- [资源核对](assets.py)在 Cargo 锁文件与注册表压缩包逐项核对后，进一步限定 ICU 的编译数据、ort 张量复制使用的恒等模型和 rustls-pki-types 标识符文件的来源、相对路径和摘要。未知项停止打包。二者各自的 `reviewed_package_inputs` 保存清单。

## 原生局部修改

[Windows 输入补丁](../../third_party/gpui-pre-windows/PATCH.md)与 [AccessKit 退役补丁](../../third_party/accesskit_windows/PATCH.md)各自在包内写明来源、上游版本、修改范围和撤回条件。正式构建从锁文件解析到项目内的明确路径。审核脚本比对所选版本、上游归档标识、源提交和完整目录摘要。按 UTF-8 相对路径的升序拼接文件名、NUL、文件 SHA256 小写十六进制和换行，文件内容的 CRLF 预先归一为 LF。拒绝重解析点。变更文件、来源标识或版本须重新比对原始发行包并核定差异。

报告中 `source` 指向实际编译目录，`review` 区分原始发行包摘要和修改后目录摘要。随包声明还需列出本地变动、相应组件和完整许可原文。发行测试核对实际依赖图，防止落回注册表原包、收录未审核的本地依赖或错误标记许可来源。

## 安装包内容复核

`python -I -B scripts/distribution/payload.py <构建时间戳> <已核定的本机7z.exe的SHA256>` 对 `target/m7/packaging/<构建时间戳>/current` 执行只读检查。先用 `python -I -B scripts/distribution/test_payload.py` 运行负例。工具从已固定摘要的 7-Zip 读取目录和各项的有限字节流，不启动安装程序，也不解压到工作目录。核对自动及中英文证明包的文件名、侧车、清单和实际载荷。主程序、部署助手、许可、声明和安装图片逐件对照，各包共用组件必须相同。安装插件和卸载程序检查 PE 结构。此流程不覆盖真实部署、用户注册、升级回滚、运行和卸载。

## 源码身份和本地文件

[打包脚本](../package-windows.ps1)在工作树上调用 [source.py](source.py) 的 `begin` 和 `seal`。核对应用、依赖副本、锁文件、配置、图标、许可和打包工具的本地输入。只记录路径与内容的汇总摘要，不输出完整文件清单或本机路径。在编译前后均确认摘要和版本，记录限定目录的改动状态。已归档的安装器及其旧记录保持原样。

~~~powershell
python -I -B scripts/distribution/test_source.py
pwsh -NoProfile -File scripts/distribution/test_publish.ps1
python -I -B scripts/distribution/source.py check $build
~~~

前两项在 `target/m7/` 内新建私有测试目录。测试重复写入、文件或版本变化、名称碰撞、内容错误、移动后中断及竞争创建。均不运行安装器。最后一项接收本次的打包目录名，在相同工作树复核已封存的普通包和三个辅助文件，打印源码记录的摘要。核对真实载荷时仍需执行上面的 [payload.py](payload.py)。只有显式的 `-PublishLocal` 才会将普通包放入实际分发目录。

## 确认工作区的 Release 测试范围

~~~powershell
python -I -B scripts/distribution/test_workspace_tests.py
python -I -B scripts/distribution/workspace_tests.py run --jobs 2
python -I -B scripts/distribution/workspace_tests.py check $stamp
~~~

[核对程序](workspace_tests.py)连续运行锁定、离线、普通配置和全特性的两组完整 Release 测试。执行前后比对构建输入和 Cargo 工作区目标，按单元、集成与文档测试分别核对目标名、包归属、声明数量、逐项结果、忽略名单和命令退出状态。过滤测试、缺项、重复、错误构建目录、意外的失败或不完整日志均拒绝。只对本仓库的常规 Cargo 测试布局作保证，新增同名目标、需指定特性的测试或第三方自定义测试框架时应重新审查映射。

每次在 `target/release-checks/<UTC>` 创建独立目录。生成的报告不含绝对位置、原始测试行或忽略原因，原始日志不进入版本管理。只对相同工作树与提交重放，操作本身不签名。忽略项仍需按作用域进行单独授权、准备隔离夹具和实机核对，不能一次启用全部忽略测试。格式、严格 Clippy、正式程序构建及原生验收另行记录。
